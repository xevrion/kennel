# kennel guide

The full guide to kennel: a sidebar of named tabs, each one running the real `claude`, `codex`, your shell or another agent CLI, drawn with [GPUI](https://www.gpui.rs), a UI framework drawn on the GPU. There is no browser engine inside: the terminal is emulated by `alacritty_terminal` and painted on the GPU. Keyboard and mouse both work.

## Install

`packaging/install.sh` builds the app and installs it for your user, with an icon and an app menu entry: `~/.local/bin/kennel-desktop`, `~/.local/share/applications/kennel.desktop`, the icon in `~/.local/share/icons/hicolor` and the AppStream metadata in `~/.local/share/metainfo`. No sudo. `packaging/uninstall.sh` takes it out again and leaves your tabs alone.

To hand it to someone without Rust, `packaging/package.sh` makes `dist/kennel-desktop-<version>-linux-x86_64.tar.xz` (about 20 MB): they unpack it with `tar xf` and run `./install.sh`. The script prints the oldest glibc the build runs on (2.39 when built on Fedora 43, so Ubuntu 24.04 and newer). The release workflow builds on Ubuntu 22.04, so the release builds need glibc 2.35.

`packaging/release.sh` makes the Linux files of a release from one build: that tarball, a `.deb`, an `.rpm` (spec in `packaging/rpm/`) and `SHA256SUMS`, and points the `kennel-bin` PKGBUILD in `packaging/aur/` at the new tarball (nothing is on the AUR yet). The macOS and Windows zips come from `packaging/macos/build.sh --release` and the release workflow. The packages install the same files system-wide: `/usr/bin/kennel-desktop`, `kennel.desktop`, the icons, `io.github.xevrion.kennel.metainfo.xml` and the licenses. "Releasing" in [CONTRIBUTING.md](../CONTRIBUTING.md#releasing) has the steps.

`kennel-desktop --version` prints the version, for bug reports.

## Run

The app needs Rust 1.95 or newer. `rust-toolchain.toml` in this folder picks it, so build from here:

```sh
cd desktop
cargo run -p kennel-desktop            # new tabs start in the current folder
cargo run -p kennel-desktop -- ~/Coding
```

A plain `cargo build` at the repository root builds only the core library.

## From a terminal

```sh
kennel-desktop open                      # a new tab in the current folder
kennel-desktop open ~/Coding/api --codex --name "api fix"
kennel-desktop ~/Coding/api              # same as open, when kennel is running
```

`open [DIR]` adds a tab in DIR to the running kennel and shows its window, or starts kennel with that tab when none runs. `--claude`, `--codex` or `--shell` picks what it runs (default: "New tabs run" in settings) and `--name` names it in the sidebar. A DIR that is not a folder is refused with a message and exit code 1. Plain `kennel-desktop` with kennel already running just shows its window.

```sh
kennel-desktop quit                      # asks first while tabs run
kennel-desktop quit --force              # stops every tab without asking
```

`quit` asks the running kennel to quit. With nothing running it quits at once and the command returns once it is gone; while tabs run, its window comes up with the same question `ctrl+shift+q` asks, and the command says so and returns. `--force` skips the question. A kennel that isn't running is fine (exit code 0); an older kennel holding the tabs can't be asked, and that is exit code 1. (A folder called quit opens with `kennel-desktop ./quit` or `open quit`.)

### Which agent wrote this line

```sh
kennel-desktop why src/app.rs:120-134    # who wrote those lines
kennel-desktop why src/app.rs:120 --open # wake that session in a tab, to ask it
kennel-desktop why src/app.rs --json     # every line, for editors
kennel-desktop why --was src/app.rs:120  # what agents took out there
```

Inside kennel the same answer is a key away, with the session a click away: see [who wrote this line](#who-wrote-this-line). `why` reads the edits your Claude and Codex sessions made (Claude's Edit, MultiEdit and Write calls and the changes it saw a shell command make, Codex's patches) from their transcripts and replays them against the file as it is now. Lines a `git merge` or `git checkout` brought in keep the session that wrote them, and lines a formatter or a later edit only reindented, moved or wrote out again unchanged keep theirs. For each run of lines it prints the agent, how long ago, what you had asked it, how sure it is (`exact`: replayed from the transcript and unchanged since; `likely`: matched by its text, or reformatted since; `unknown`: several sessions wrote the same text) and the session id. Lines no session explains are "not from a session kennel can see": yours, or another tool's. A transcript line in a shape kennel doesn't know is skipped rather than guessed at, an edit that failed or that you rejected counts for nothing, in an edit you changed before accepting it a line the agent sent is at most `likely` and a line only you wrote counts as yours, and a file a Codex patch moved keeps who wrote its lines at its new path. It counts sessions started in the file's project, in a folder inside it, in any of its worktrees (including ones removed after merging), or in a folder that holds it, and an agent's edits count for the session that started it, with what you had asked that session. `--open` opens the session that wrote the first of those lines in a tab, or shows the tab that already has it, starting kennel if it isn't running. When several sessions wrote that text it opens none, and lists the sessions that edited the file instead. Anything in a printed prompt that looks like a key, a token or a password shows as `[secret]`, and a block you pasted into the prompt as `[pasted text]`. It reads the account kennel's own environment names (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`) and every second account a folder in kennel points to with its environment (read from kennel's `tabs.json`, which it never changes). Claude keeps a project's sessions in a folder named after the project's path, cut short and ending in a hash when the path is over 200 characters; kennel works out that name the way Claude Code 2.1 does, so long paths are found too.

`--was` answers the other question: what used to be there. It lists the lines sessions took out at those lines (anywhere in the file without a line) that the file no longer has, newest first: where they were ("above 12" when the session took them out, "at the end" when they were last, or the lines it put in their place when it changed them: "12-13", or "12, 16" when lines went in between those since), the agent, how long ago, how sure kennel is, the session id, what you had asked it, and the lines themselves, up to 12 of each. It works them out in the same replay of the edits as `why`, following each place, and each line put in it, through every later edit to the file as it is now. A place is `exact` when a Claude patch with line numbers took the lines out of Claude's own copy of the file and the lines on both sides of it, and those put in it, are unchanged since; `likely` when its place was found by text (a Codex patch, an edit matched by its old text, a file written whole), the edit was one you changed before accepting it, or a line beside it or in it changed since; and `unknown` for a session kennel can't fully read, or when the diff of a long file with many changes ran out of time and settled for a rough answer at that place. Of a rough answer, only lines the file didn't have anywhere right after the edit are listed, so a line that was only moved or kept is never said to be taken out. Only lines in the agent's own copy of the file count: a file it made anew had nothing in it to take out, even when you had deleted the old one by hand, and a file it wrote whole took out only what the file it replaced had, as Claude logged it, not lines you had deleted from it by hand; when Claude logged no copy of that file, what the write took out is `unknown`. In an edit you changed before accepting it, lines the text Claude sent still had were taken out by you, and so were lines outside the text it asked to take out (a file it wrote whole asks for all of it), so they aren't listed. A line is listed only while the file has fewer lines like it than the copy the edit went in on had, so lines in the file again, put back or moved elsewhere, aren't listed, even when others the same edit took out with them are still gone: of those, only the lines the file no longer has are listed, and at most `likely`, since which copy of a line is the one the edit took out is then a guess. Nor are blank ones listed, nor lines a session took out that it had put in for the same prompt (an agent reworking what it just wrote). Lines it had written for an earlier prompt count. Lines taken out, put back where they were and taken out again are listed once, for the edit that took them out last, and not at all when no edit did. The same line taken out twice, as two copies of it, is listed twice. Only this checkout's edits are followed, not a worktree's merged in. `--open` opens the session that took out the newest of them, unless kennel isn't sure which; when it isn't sure of the newest but is of an older one, it opens that one and says so. `--json` gives them under `removed`: `replaced_by` is the lines of the file now that the edit put in their place, and `line` the first of those, or the line they were above when none are left. It shows what was taken out; putting it back is up to you for now.

### Your tabs, for scripts

```sh
kennel-desktop tabs                      # every tab and what it is doing
kennel-desktop waiting                   # the tabs waiting on you, and what they ask
kennel-desktop events                    # a line each time a tab changes, until ctrl+c
```

These only read: nothing they do can open, close or type into a tab. `tabs` lists every tab in sidebar order with its agent, its state and its folder. `waiting` lists the tabs waiting on you, the longest first, with what each asks once its transcript has said ("Run git push", "Asks: which database?"). `events` prints a line each time a tab opens, closes or changes, and ends when kennel quits. Add `--json` to any of them for scripts. The running kennel answers on its doorbell (the socket in its state folder, a named pipe on Windows), only to your own user; nothing listens on a network port. With no kennel running, `tabs` reads `tabs.json` without changing it and shows every tab asleep, `waiting` shows none, and `events` says kennel is not running (exit code 1). While kennel's old terminal UI holds the tabs, `tabs` shows each one's state as `unknown`. (A folder called tabs, waiting or events opens with `kennel-desktop ./tabs` or `open tabs`.)

Each tab in `--json` has:

| field | what it is |
|---|---|
| `id` | a number for the tab while this kennel runs (a new one next start); `null` from `tabs.json` |
| `name` | its name in the sidebar |
| `dir` | the folder its program runs in |
| `folder` | the sidebar folder it sits in, or `null` |
| `agent` | `claude`, `codex`, `shell` or the name of your own agent |
| `session` | the claude or codex session id it resumes, or `null` |
| `state` | `working`, `waiting` (on you), `awake`, `asleep`, `exited` (its program ended or couldn't start) or `unknown` |
| `since` | when it took that state, in unix seconds, as far as this kennel saw |
| `asks` | what it waits on you for, while `waiting` and once known, or `null` |
| `unseen` | it finished while you were on another tab, and you haven't looked |
| `share` | its share of the account's 5-hour window in whole percent, once kennel has worked it out (see [which tab is eating your limit](#which-tab-is-eating-your-limit)), or `null` |
| `brake` | the tab's own brake in percent, or `null` |
| `braked` | a brake stopped it, and the window hasn't started over since |
| `active` | the tab the window shows |
| `pinned` | it is pinned above the folders |

`events --json` prints one JSON object per line. The first is `{"event":"tabs","at":...,"tabs":[...]}`, every tab as it is when you start listening; after it come `opened` and `closed`, each with the `tab`, and `changed`, with the `tab` as it is now and `was`, the state it had before. `at` is the time in unix seconds. Anything about a tab changing counts, its share or its name too, so a script looks at `was` and `tab.state` for the moves it cares about. What a waiting tab asks is read from its transcript just after it starts waiting, so it usually comes as a second `changed`, with `was` still `waiting`.

```sh
# "2 waiting", for a status bar or a shell prompt
kennel-desktop waiting --json | jq length

# the names of the tabs at work
kennel-desktop tabs --json | jq -r '.[] | select(.state == "working") | .name'

# a line each time a tab starts waiting on you, and what it asks
kennel-desktop events --json | jq --unbuffered -r \
  'select(.event == "changed" and .tab.state == "waiting" and .was != "waiting")
   | "\(.tab.name) waits: \(.tab.asks // "on you")"'

# a line each time an agent finishes its turn
kennel-desktop events --json | jq --unbuffered -r \
  'select(.event == "changed" and .was == "working" and .tab.state == "awake") | .tab.name'
```

On Windows these work from PowerShell, cmd and Git Bash alike. `kennel-desktop.exe` has no console window of its own, so in PowerShell and cmd its lines appear after the next prompt; press enter for a fresh one. Those two don't wait for it either, so the exit code of `quit` never reaches `%ERRORLEVEL%` or `$LASTEXITCODE`: run it from a batch file or Git Bash, or in PowerShell as `Start-Process -Wait -PassThru kennel-desktop quit`. A second launch, from a terminal or the Start menu, brings the running kennel's window to the front.

#### Transcripts kennel hasn't checked

Claude Code and Codex don't document their transcripts, and a new release can change them. kennel's readers were checked on hand-written transcripts from claude 1.0 to 2.1 and codex 0.30 to 0.60; that range is built in, and nothing is looked up. Each transcript names the version that wrote it, and as kennel reads one it counts the edit records and token counts it reads and the ones in a shape it doesn't know. An edit is one record, whether kennel read its call, its outcome or both, and becomes one it doesn't know when either is in a shape it doesn't know; the messages claude writes itself for an API error, which count no tokens, count neither way. A session from a version outside that range with at least 2 such records, and at least 1 in 5, is left unread: `why`, "Who wrote this?" and `lsp` say `unknown` for every line it wrote, where they would otherwise have guessed from the part they could still read, and `why` says why on a line of its own, for such a session that edited the file or that kennel could read no edit of ("note: claude 3.0.1 transcripts aren't fully read yet, so what session … did here shows as unknown (4 of 10 edit records are in a shape kennel doesn't know; it was checked on claude 1.0 to 2.1)"). `--json` lists those sessions under `unread`. The brake gets no share for such a session either (see [the brake](#the-brake)). A session from a version in the range has each odd record skipped on its own, as before, since a version kennel was checked on writes the shapes it knows. What this can't catch is a format so changed that kennel finds no edit record or token count in it at all: such a session reads as one that edited nothing, and the lines it wrote show as not from a session kennel can see.

### What the agents did here

```sh
kennel-desktop log                       # this folder's project, newest first
kennel-desktop log ~/Coding/api --since 2d
kennel-desktop log --file src/app.rs     # only the changes to one file
kennel-desktop log --since 2026-11-01 --json
```

`log` lists what your Claude and Codex sessions did in a project, newest first, the way `git log` lists commits. Each entry is one thing you asked a session: the agent, the session id, when you asked and what, the files its answer changed (with lines added and removed, or "written" for a file it wrote whole, or "deleted") and the commands it ran, in the order it ran them. Prompts that changed nothing and ran nothing are left out. It finds the sessions and edits the way `why` does, so worktrees, agents a session started and a second account count the same, and what git brought in through a session's commands is not counted as its own.

Every command is listed whole, however long, and however many a session ran, from transcripts of any size, with its spaces and its lines as the agent wrote them (the lines after the first, a heredoc's say, line up under it). Those an agent the session started ran show as `agent $ ...`, and what Codex typed into a command still running as `typed: ...`. A session started in the project (or in the folder asked about, for a folder inside it) lists all of its commands. A session started in a folder above the project, such as your home folder, lists the commands from answers that changed files listed here and any command that names the folder by its path; its entry says where it was started, since the rest of its commands may have run anywhere. Sessions started anywhere else, a folder beside the project included, are not read, so a `rm -rf ../api` run from a folder next to `api` is not listed. A session resumed into a new id lists each command once. A transcript kennel could not read is named at the top, so you know its commands are missing.

`--since` takes `90m`, `6h`, `2d`, `1w` or a day (`2026-11-01`, from midnight on your clock). `--file` lists only the edits to that file, which may be gone by now, with the commands from the same answers and any command that names the file. A relative `--file` is from the folder given, or from the current folder without one. A prompt that holds something like a key or a token shows it as `[secret]`. In a command only what is plainly a secret is: a key by its known prefix, a signed token, the value of a `NAME=value` whose name has a part that says token, password or pass (so not `--passive` or `--tokenizer`), or has secret, credential, auth or API key anywhere in it (so `--authority` too, but not `--author` or `--authors`), or `_KEY` (but not one whose last part is `FILE`, `DIR`, `PATH` or `FOLDER`, or a table's key such as `primary_key`), the word after a flag named like that (`--client-secret hunter2`) unless it is another flag, but never a `$VAR` or `$(cat pw)`, bare or in double quotes (in single quotes a `$` is only part of the secret, and a single-quoted secret ends at its closing quote only when a substitution such as `"$(...)"` follows it, which is shown; anything else after it, like the `'"'"'` that escapes a quote in a password, is masked with it), the password in a URL (`postgres://root:[secret]@db`) and a query parameter named like that (`?api_key=[secret]`), what follows `Bearer` (but not `&&` or `|`), a pasted private key, whose name ends in `PRIVATE KEY` or `PRIVATE KEY BLOCK`, from its `-----BEGIN RSA PRIVATE KEY-----` line to its END line when everything between is the key's base64 and its own headers, quoted or not and with its lines written as `\n` or not (a PGP block's `Comment:` may hold a link or end in an address such as `me <a@b.c>`, but a header with a quote, `;`, `&`, `|`, `$`, a backtick or another `<` or `>` in it makes a command's block not count as a key, so it is shown; since a command can run what it holds, a line in it that could run, such as `reboot`, `Python3`, a short path (`bin/Deploy2Production` too) or `PATH==`, is shown, with the rest of the key from there, unless it is as wide as the key's other lines or is a last line, after lines all that wide, that ends the key's base64 at a multiple of 4 characters, as every real key's does, which can't be told from a real key's and is masked), and a word with `-----BEGIN` in it but no key after it. Other long words stay, so that a path a command removed is not hidden. After a secret's name a value stays only when it starts like a path (`/`, `./`, `../` or `~/`), has nothing but letters, digits, dots, dashes, underscores, slashes and `~` in it, and isn't a long mix of letters and digits; after `Bearer` also a folder such as `src/` or a file with an extension such as `src/auth.rs` made of those letters. So a secret with a slash, a `+` or a `=` in it is still masked. The text and the JSON are masked alike. In the text, a control character in a prompt or a command (an escape, say) is shown as `^[` and so on rather than sent to your terminal; the JSON keeps it, escaped. `log` has so far been tried only on a Mac.

### In your editor

`kennel-desktop lsp` is a language server: an editor that speaks the Language Server Protocol starts it and talks to it over its standard input and output, with no socket and no network. Hover a line and it says which session wrote it, how long ago, how sure kennel is, what you had asked and the session's id. Where kennel isn't sure enough to name one (several sessions wrote the same text) it says "unknown", and a line no session kennel can see wrote gets no hover at all. In editors that show code lenses, the first line of each run of lines a session wrote gets one ("claude 2h ago: add the router"); picking it opens that session in the running kennel, as `why --open` does. With kennel not running it says so and gives the `why --open` line to run. The answer comes from the editor's own copy of the file, saved or not. A project's sessions are read when the editor starts the server in it or first opens one of its files (a hover until then says how far the read has got), and read again when you save a file or ask about one more than 30 seconds after the last read, then only what was added since. Nothing runs between requests.

Neovim 0.11 and later:

```lua
vim.lsp.config('kennel', { cmd = { 'kennel-desktop', 'lsp' }, root_markers = { '.git' } })
vim.lsp.enable('kennel')
-- Code lenses: show them, and run the one under the cursor with <leader>k.
vim.api.nvim_create_autocmd({ 'BufEnter', 'BufWritePost' }, { callback = function() vim.lsp.codelens.refresh() end })
vim.keymap.set('n', '<leader>k', vim.lsp.codelens.run)
```

With nvim-lspconfig on an older Neovim:

```lua
local configs = require('lspconfig.configs')
if not configs.kennel then
  configs.kennel = { default_config = {
    cmd = { 'kennel-desktop', 'lsp' },
    root_dir = require('lspconfig.util').root_pattern('.git'),
    single_file_support = true,
  } }
end
require('lspconfig').kennel.setup({})
```

Helix, in `languages.toml` (Helix shows no code lenses; `space k` shows the hover):

```toml
[language-server.kennel]
command = "kennel-desktop"
args = ["lsp"]

[[language]]
name = "rust"
language-servers = ["rust-analyzer", "kennel"]
```

Zed starts only the language servers its extensions bring, so it needs a small extension whose `language_server_command` runs `kennel-desktop` with the argument `lsp`; kennel doesn't ship one. VS Code needs a generic language client extension (one that starts a server from a command you give it for the file types you pick): give it `kennel-desktop` with the argument `lsp`. Some add `--stdio`, which kennel accepts. None of these setups has been tried in the editor itself yet; the server is tested by scripted sessions over pipes, so far only on a Mac.

## Closing the window

Closing the window while tabs are running, from the compositor or from kennel's own close button, closes only the window: the agents keep working, finished and waiting notifications still come, and one notification says kennel is still running. Open kennel again from the app menu or a terminal, or click any kennel notification, and the window comes back exactly as it was, scrollback and all. Dialogs and the find bar close with the window. `alt+q` or `ctrl+shift+q` quits for real and stops every tab, asking first while tabs run.

On a panel with a tray (KDE, most tiling-WM panels, or GNOME with the AppIndicator extension), kennel sits in the tray while it runs. Its menu shows the window, lists the tabs waiting on you (click one to go there), starts a new tab, sleeps idle tabs, and quits. The icon gets an amber dot while a tab waits on you. Turn the tray off in settings. Without a tray (GNOME without the AppIndicator extension, some tiling setups, or the tray turned off), a quit button joins the sidebar's footer (with a tray, quitting stays in its menu so the footer keeps its room), and the settings and the "still running" notification say how to quit instead. That notification offers "Quit kennel" too, where the notification server supports actions (GNOME and KDE show it as a button; lightweight notification daemons offer it from their action menu): it brings the window back to ask while tabs run. `kennel-desktop quit` works from any terminal. With nothing running, closing the window quits, and kennel also quits by itself once the last running tab ends while the window is closed. Turn "Keep agents running when the window is closed" off in settings to have closing the window ask to quit instead.

The Windows and macOS builds have the same menu in their own places. On Windows kennel's icon sits in the notification area: a click brings the window up, a right click opens the menu, and the icon gets the amber dot. Windows may first put it under the ^ overflow; drag it onto the taskbar, or turn it on under Settings > Personalization > Taskbar. On macOS it sits in the menu bar, drawn in the menu bar's colors, so the dot there is a plain one; any click opens the menu, and kennel's words for quitting say "menu bar" instead of "tray". Notifications there are the system's own: toasts on Windows, the notification center on macOS, where only kennel.app may post them (a bare `cargo run` build shows none). Clicking one brings the window up on its tab, and the "still running" one has the "Quit kennel" button.

## First run

A new install opens on a welcome that says how many Claude and Codex sessions kennel found on this computer and lists the newest, with the newest one selected so `enter` reopens it. A small "Getting started" list at the bottom of the sidebar names the five keys that matter and ticks each one off as you use it. Once they are all ticked it goes on to "Safety nets": undo (`alt+shift+u`), who wrote a line (`alt+shift+y`) and the brake (right-click a claude or codex tab and pick "Set a brake"), then folds away. The x on its header hides it at any time. Nine one-time tips explain something the first time you meet it (the status marks, a tab gone to sleep, sleeping tabs once three agents run at once, folders, the switcher, earlier sessions in a folder, the first copy undo keeps, a tab's share of your 5-hour window), never more than one at a time; turn them off in Settings › Tabs. Bring the list back from the key sheet (`alt+/`) or settings. People who used kennel before the list existed don't see it or the tips, and a list finished in an earlier build stays finished.

## Themes

Settings › Appearance has 33 themes, 22 dark and 11 light, with a dark pick and a light pick that follow your desktop (or stay on one), and an accent of your own if you want one. A test checks every theme's text, marks, selection and keyboard focus ring for contrast. kennel's own theme comes first, then kennel black: true black (`#000000`) behind the window, the sidebar and the terminal, for OLED screens, with kennel's amber for what waits on you, warm white for work going on, and its green and red. Menus and dialogs sit one step above the black so their edges show, and a hairline sets the sidebar apart.

Things move only while they change: a segmented choice slides its thumb to what you pick, a switch's knob stretches while you press it and travels when you let go, and buttons, rows, segments and badges show a fill under the pointer and a stronger one as you press them. With the system's reduce motion setting on, or when kennel draws without a GPU, the thumb and the knob snap into place instead.

## Keys

These are the keys on Linux. macOS uses `cmd` keys and Windows stays off `alt` (see [your own keys](#your-own-keys) for every one on each system), and any key can be changed in Settings › Keys.

| key | |
|---|---|
| `alt+n` | new tab |
| `alt+g`, `ctrl+shift+p` | open an existing session; tabs you closed lately are listed first, the highlighted session's last turns show under the list, and `tab` in there searches inside the sessions and what your tabs printed |
| `alt+shift+b`, in the picker or the library | fork the highlighted claude session into a new tab (see [forking a session](#forking-a-session)) |
| `alt+shift+n` | continue the tab's session, or the highlighted one in the picker or the library, in a new codex tab or on another account (see [continue in another agent or account](#continue-in-another-agent-or-account)) |
| `alt+shift+c` / `alt+shift+p`, in the picker or the library | copy the highlighted session's id / its transcript's path |
| `alt+shift+g`, or the clock button at the bottom of the sidebar | the session library: every session, by project or by day, and what the selected one did (see below) |
| `alt+shift+y` | who wrote a line of a file, and ask that agent why (see [who wrote this line](#who-wrote-this-line)) |
| `ctrl+shift+k` | go to a tab or folder: type a few letters of its name, folder or path |
| `alt+u` | go to the tab that needs you (see below) |
| `alt+j` / `alt+k`, `ctrl+tab` / `ctrl+shift+tab` | next / previous tab |
| `ctrl+1` … `ctrl+9` | jump to a tab (`ctrl+9` is the last one); hold `ctrl` a moment to see each tab's number |
| `alt+shift+j` / `alt+shift+k` | move the tab down / up |
| `alt+e`, or double-click the tab or its name over the pane | rename the tab |
| `alt+shift+e` | add or edit the tab's note |
| `alt+a` | write the tab's next message; kennel types it in when the agent is free |
| `alt+i` | inbox: what finished, asked, failed or slept, newest first; `r` marks it all read, `s` snoozes the selected row's tab |
| `alt+shift+s` | snooze the tab: 30 min, then 1 hour, until you open it, then off (see [while agents work](#while-agents-work)) |
| `alt+shift+i` | look at the tab's images |
| `alt+z` | sleep the tab |
| `alt+shift+z` | sleep every idle tab but the one you're on |
| `alt+l`, or click the awake count (`2/5`) or the usage meter in the sidebar | plan usage: Claude and Codex limits, each tab's share of them, and memory, with a button to sleep idle tabs |
| `enter` | wake a sleeping tab |
| `alt+w`, `ctrl+shift+w`, or middle-click the row | close the tab |
| `ctrl+shift+t` | reopen the tab you closed last, into the same session |
| `alt+shift+u`, or "Undo changes…" in the tab menu | the tab's timeline: undo what an agent did to its folder (see below) |
| `alt+s` | show or hide the sidebar |
| `ctrl+f6` | the keys go from the terminal to the window's buttons: `tab` / `shift+tab` to the next / previous one, `enter` or `space` to press it, `esc` (or `ctrl+f6` again) back to the terminal |
| `alt+shift+h`, or click "3 asleep" under the tabs | hide sleeping tabs in the sidebar, or show them again |
| `alt+=` / `alt+-` / `alt+0` | everything bigger / smaller / back to 100%: the sidebar, dialogs, settings and text, from 80% to 150% (also Settings › Appearance › "Interface size"); the terminal grows with it, on top of its own font size |
| `ctrl+=` / `ctrl+-` / `ctrl+0` | only the terminal font bigger / smaller / back to 14 px |
| `shift+pgup` / `shift+pgdn`, or the wheel | scroll back |
| `ctrl+shift+f` | find in the tab's scrollback: `enter` / `shift+enter` (or `up` / `down`) for the older / newer match, `esc` to close |
| `alt+h` | keyboard hints: label every path, link, git hash and session id on screen, then type a label to open it; `shift` with a label copies it, `w` before a label asks who wrote that file (see [keyboard hints](#keyboard-hints)) |
| `ctrl+shift+c` / `ctrl+shift+v` | copy / paste |
| `alt+/` | all keys: type to filter, `enter` runs the selected one |
| `alt+q`, `ctrl+shift+q` | quit: asks first, then stops every tab (closing the window keeps them running) |

Everything else goes to the program in the tab. The `alt` keys above never reach it, so in a shell `alt+u` (upcase word), `alt+e` and the others are kennel's; `esc` then the letter still sends them. Right-click a tab for its menu, drag a tab to reorder, and drag the divider to resize the sidebar. Drag the empty part of the sidebar's header, or the "kennel" in it, to move the window, as you would its title bar. Hold a dragged tab over a folded folder to open it; it folds again if the tab lands elsewhere. Click the path over the pane to copy it. While you are scrolled back in a terminal, a "New output" pill shows when lines arrive below; click it to go back to the bottom. Selecting text copies it to the primary selection, and middle-click pastes it. A copy (both ways) leaves out the spaces at the end of every line, and in a claude tab also the indentation all the copied lines share, which claude's layout adds (two columns in front of its replies and code blocks): only the shared part goes, so a code block keeps its own indentation, and a first line you began partway into counts with the indentation it has on screen, unless it starts with a mark like claude's ⏺. In programs that use the mouse, hold shift to select. Drop files from a file manager onto a running tab and their paths are pasted, the same way `ctrl+shift+v` pastes: one space apart, in single quotes when a path has spaces, quotes or other characters a shell would read, and a space after the last one. The pane outlines itself while files are over it. A file whose name has control characters (a newline, an escape) is left out with a note, since the program in the tab could read those as keys. A fish tab gets single quotes with a backslash before each quote and backslash inside, a PowerShell tab single quotes with a quote inside doubled (curly quotes too), and a nushell tab single quotes (a raw string `r#'…'#` when the path has a quote). On Windows a Git Bash tab gets them as above, and cmd, claude and codex in double quotes, the way Windows Terminal pastes them.

On a Mac, Option types characters (é, ü, and `@` on many layouts) as it does in the system's own terminal. Settings › Tabs › "Use option as meta" makes the left, the right or both Option keys send `esc` and the key instead, like `alt` elsewhere, for moving by words in a shell and for claude's and codex's `alt` keys; one side leaves the other for typing. The menu bar has kennel's menu, Edit (copy, paste, and the system's emoji and dictation) and Window (`cmd+m` minimizes). On Windows, AltGr types its characters and is never read as `ctrl+alt`.

`alt+u` goes to a tab whose agent is waiting on you, the one that has waited longest first, and when none is, to a tab that finished while you were on another one and you haven't looked at yet. Press it again for the next one. A tab folded away in a collapsed folder still gets its row while you are on it. When nothing needs you it says so. In the quick switcher, a hint shows `alt+u` while some tab needs you.

`ctrl+shift+k`, the quick switcher, opens with your awake tabs on top, wherever they sit in the sidebar: the ones waiting on you, then the ones working, then the rest, each with the one you were on most recently first. The sidebar's order follows. It opens on the tab you were on before this one, so `ctrl+shift+k` then `enter` flips between two tabs. Typing searches every tab and folder, with awake tabs first among equal matches.

Closing a tab never deletes its session, so it can come back: `ctrl+shift+t` reopens the tab you closed last exactly as it was, with its name, folder and path, resuming the same session (`claude --resume <id>`, `codex resume <id>`), and pressing it again goes further back. The picker (`alt+g`) lists the last 20 closed tabs under "Recently closed", shells and other agents included. A tab whose session is open again by then is switched to instead of opened twice, and opening its session another way takes it off the list. The list lives in `closed.json` next to `tabs.json`.

In the new tab dialog, `up` / `down` pick what the tab runs from its row of four (claude, codex, a shell and one other agent), `ctrl+1` to `ctrl+4` pick one of the four directly, `alt+m` opens "More agents" (see "Other coding agents") and `alt+b` turns "In a new worktree" on or off (see below). In the folder environment dialog `enter` starts a new line and `ctrl+s` saves; in the add-agent form `tab` moves to the next field and on to the buttons.

### Without a mouse

Every button, switch, segmented choice and stepper takes the keyboard. In a dialog, a menu or a popover `tab` and `shift+tab` go through its controls and back round to its field, never to the window behind it, and `enter` or `space` presses the one the keys are on. In the picker, the library and the new tab dialog, where `tab` already has a job (searching inside, completing a folder), `shift+tab` goes through their buttons. In settings `tab` goes down the page, control by control; on the theme cards and on the list of keys the arrow keys move inside them and `tab` goes on. `down` from the search field goes straight to the themes. `esc` closes every dialog, menu, popover and the image viewer, and the keys go back to where they were before it opened, the terminal, its find bar or the button that opened it, as long as you are on the same tab. In the window, `ctrl+f6` moves the keys from the terminal to the sidebar's and the pane's buttons, the toasts and getting started, and `esc` brings them back. A ring in the theme's accent, solid and checked against every theme like the text is, shows where the keys are once you use the keyboard; a click on a button leaves the keys where they were, as before. The rows of a list are not stops, so `tab` doesn't walk every row: the arrow keys move through sessions, menu items and other lists in dialogs, and the tab keys above (`alt+j`, `ctrl+shift+k` and the rest) through the sidebar's tabs. Buttons, switches and choices also carry a name and a role for screen readers, through the accessibility support in GPUI; this has not been tried with a screen reader yet.

## Your own keys

kennel's keys are yours to change. In Settings › Keys every action is listed with the keys it has now: click one, or `tab` to the list, pick one with `up` / `down` and press `enter`, then press its new key. `esc` cancels. A key another action has says which, and `enter` swaps the two (that one gets the old key, where it can have it); a key that would get in a tab's way, like `ctrl+c`, says how, and `enter` uses it anyway. `backspace`, or the arrow at the end of its line, puts an action back on its own keys, and "Reset all" does that for every one once you press it a second time. A change saves at once, and the key sheet, tooltips, buttons and hints show the new key straight away.

Settings writes `keys.json`, in kennel's state folder next to `desktop.json` (`~/.local/state/kennel/keys.json`, or `$KENNEL_STATE_DIR/keys.json`). It is small enough to write by hand too, and settings keeps what you wrote, changing only the actions you change there; it leaves a file with a mistake in it alone until you fix it:

```json
{
  "version": 1,
  "keys": {
    "new-tab": "ctrl+t",
    "next-tab": ["alt+j", "ctrl+pagedown"],
    "sleep-tab": null
  }
}
```

- An action named in the file gets exactly the keys it lists: one key, a list, or `null` / `[]` for none. Actions it doesn't name keep their own.
- Keys are written like everywhere in kennel, `ctrl`, `alt`, `shift` and `super` (or `cmd`) joined by `+`, any case and order; `ctrl++` is the plus key, and `mod` is `ctrl` (`cmd` on a Mac). Keys can be a character, `enter`, `tab`, `space`, `esc`, `backspace`, `delete`, `insert`, `home`, `end`, `pgup`, `pgdn`, the arrows or `f1` to `f24`.
- A key you give one action is taken from any other that had it, which a toast mentions. Two entries asking for the same key leave it with the first.
- A key that works while a terminal or a dialog's text field has focus needs `ctrl` or `alt` (or is a function key, or `shift+insert`), or it would take your typing. Only `wake-tab` and `retry-tab`, on a tab's card, can be a plain key. A key claude, codex or your shell already use (`ctrl+r`, `alt+b`), or a function key htop and mc use, works, with a note that the tab won't get it any more.
- Mistakes are told in a toast and skip only their own entry. A file that isn't valid JSON is ignored whole, and kennel's own keys apply until it reads.
- kennel reads the file again when its window comes to the front and when settings opens, so a change shows without a restart. The key sheet (`alt+/`), tooltips, buttons and hints all show your keys.

Keys inside a dialog, a menu, the find bar or a confirm (arrows, `enter`, `esc`, `tab`, `y` / `n`) stay as they are.

On Windows no key kennel starts with holds `alt`. Programs running in the background take `alt` keys for the whole system, so a press never reaches kennel: graphics drivers' overlays (`alt+z`, `alt+r`, `alt+f1`, `alt+f9`) and assistant apps (`alt+space`, `alt+g`). kennel's own keys there are `ctrl+shift` and a letter, which a program in a terminal can't tell from `ctrl` and the letter and so never uses, mostly the Linux key's letter. Windows Terminal binds keys of the same kind, and kennel takes them for the same things (new tab, close, find, copy, paste). It stays off `ctrl+shift` with `e`, `g`, `i`, `l`, `o`, `r` and `s`, which graphics drivers record, stream and take screenshots with. Where Windows has a key of its own for something, kennel uses it: `f1` for help, `f2` to rename, `ctrl+pgdn` / `ctrl+pgup` for the next and previous tab. In a dialog or on a card, where no terminal has focus, `ctrl` and a letter is free. Settings warns about a key with `alt` on Windows.

On a Mac kennel's keys are `cmd` keys, which a terminal never passes to the program in it, and Option is left to type characters. kennel stays off the keys the Mac already has a use for: `cmd+z` (undo), `cmd+k` (clear), `cmd+h` and `cmd+m` (hide and minimize) and `ctrl` with an arrow (Mission Control).

The actions, with their keys:

| id | what | Linux | macOS | Windows |
|---|---|---|---|---|
| `new-tab` | new tab | `alt+n` | `cmd+t`, `cmd+n` | `ctrl+shift+n` |
| `open-session` | open a session | `alt+g`, `ctrl+shift+p` | `cmd+o` | `ctrl+shift+p` |
| `library` | the session library | `alt+shift+g` | `shift+cmd+o` | `ctrl+shift+a` |
| `who-wrote` | who wrote a line of a file | `alt+shift+y` | `cmd+y` | `ctrl+shift+j` |
| `quick-switch` | go to a tab or folder by name | `ctrl+shift+k` | `cmd+p` | `ctrl+shift+k` |
| `needs-you` | go to the tab that needs you | `alt+u` | `cmd+u` | `ctrl+shift+y` |
| `inbox` | the inbox | `alt+i` | `cmd+i` | `ctrl+shift+m` |
| `snooze-tab` | snooze the tab | `alt+shift+s` | `alt+cmd+z` | `ctrl+shift+end` |
| `queue-message` | the tab's next message | `alt+a` | `shift+cmd+a` | `ctrl+shift+enter` |
| `hand-off` | continue the session in another agent or account, for the tab or the library's highlighted session | `alt+shift+n` | `alt+cmd+n` | `ctrl+shift+f2` |
| `next-tab`, `prev-tab` | next / previous tab | `alt+j`, `ctrl+tab` / `alt+k`, `ctrl+shift+tab` | `shift+cmd+]`, `ctrl+tab` / `shift+cmd+[`, `ctrl+shift+tab` | `ctrl+tab`, `ctrl+pgdn` / `ctrl+shift+tab`, `ctrl+pgup` |
| `select-tab-1` … `select-tab-9` | jump to a tab | `ctrl+1` … `ctrl+9` | `cmd+1` … `cmd+9` | `ctrl+1` … `ctrl+9` |
| `move-tab-down`, `move-tab-up` | move the tab | `alt+shift+j` / `alt+shift+k` | `shift+cmd+down` / `shift+cmd+up` | `ctrl+shift+pgdn` / `ctrl+shift+pgup` |
| `rename-tab` | rename the tab | `alt+e` | `cmd+e` | `f2` |
| `note-tab` | the tab's note | `alt+shift+e` | `shift+cmd+e` | `shift+f2` |
| `sleep-tab` | sleep the tab | `alt+z` | `alt+cmd+s` | `ctrl+shift+z` |
| `sleep-idle` | sleep every idle tab | `alt+shift+z` | `alt+shift+cmd+s` | `ctrl+shift+x` |
| `wake-tab` | wake a tab, on its card or the selected tabs in the sidebar | `enter` | `enter` | `enter` |
| `retry-tab` | try a failed start again, on its card | `alt+r` | `cmd+r` | `ctrl+r` |
| `close-tab` | close the tab | `alt+w`, `ctrl+shift+w` | `cmd+w` | `ctrl+shift+w` |
| `reopen-tab` | reopen the tab you closed | `ctrl+shift+t` | `shift+cmd+t` | `ctrl+shift+t` |
| `timeline` | the tab's timeline, to undo what an agent did | `alt+shift+u` | `shift+cmd+u` | `ctrl+shift+backspace` |
| `new-folder` | new folder | `ctrl+shift+n` | `shift+cmd+n` | `ctrl+shift+d` |
| `toggle-sidebar` | show or hide the sidebar | `alt+s` | `cmd+b` | `ctrl+shift+b` |
| `focus-controls` | the keys to the window's buttons and back | `ctrl+f6` | `cmd+f6` | `ctrl+f6` |
| `show-images` | look at the tab's images | `alt+shift+i` | `shift+cmd+i` | `ctrl+shift+space` |
| `hide-sleeping` | hide or show sleeping tabs | `alt+shift+h` | `shift+cmd+h` | `ctrl+shift+h` |
| `show-usage` | plan usage and memory | `alt+l` | `cmd+l` | `ctrl+shift+u` |
| `zoom-in`, `zoom-out`, `zoom-reset` | terminal font | `ctrl+=`, `ctrl++`, `ctrl+shift+=` / `ctrl+-` / `ctrl+0` | `cmd+=`, `cmd++` / `cmd+-` / `cmd+0` | the same as Linux |
| `interface-bigger`, `interface-smaller`, `interface-reset` | interface size | `alt+=`, `alt++`, `alt+shift+=` / `alt+-` / `alt+0` | `ctrl+cmd+=`, `ctrl+cmd++` / `ctrl+cmd+-` / `ctrl+cmd+0` | `ctrl+shift+.`, `ctrl+>` / `ctrl+shift+,`, `ctrl+<` / none (settings steps it back) |
| `copy`, `paste` | in a terminal | `ctrl+shift+c` / `ctrl+shift+v`, `shift+insert` | `cmd+c` / `cmd+v` | `ctrl+shift+c`, `ctrl+insert` / `ctrl+shift+v`, `shift+insert` |
| `find` | find in the terminal | `ctrl+shift+f` | `cmd+f` | `ctrl+shift+f` |
| `hints` | keyboard hints in the terminal | `alt+h` | `shift+cmd+j` | `ctrl+shift+;`, `ctrl+:` |
| `settings` | settings | `ctrl+,` | `cmd+,` | `ctrl+,` |
| `help` | the key sheet | `alt+/`, `alt+shift+/`, `alt+?` | `cmd+/`, `cmd+?` | `f1`, `ctrl+shift+/` |
| `quit` | quit | `alt+q`, `ctrl+shift+q` | `cmd+q` | `ctrl+shift+q` |
| `close-window` | close the window, tabs keep running | none | `shift+cmd+w` | none (`alt+f4` closes it) |
| `toggle-worktree` | "In a new worktree", in the new tab dialog | `alt+b` | `shift+cmd+b` | `ctrl+b` |
| `focus-task` | the task field, in the new tab dialog | `alt+t` | `alt+cmd+t` | `ctrl+t` |
| `more-agents` | "More agents", in the new tab dialog | `alt+m` | `shift+cmd+m` | `ctrl+m` |
| `env-save` | save, in the folder environment dialog | `ctrl+s` | `cmd+s` | `ctrl+s` |
| `library-days` | by project or by day, in the library | `alt+d` | `cmd+d` | `ctrl+d` |
| `library-folder` | only the selected session's project, or every project, in the library | `alt+f` | `shift+cmd+f` | `ctrl+shift+f` |
| `library-agent` | every agent, claude only, codex only, in the library | `alt+c` | `cmd+j` | `ctrl+j` |
| `session-fork` | fork the highlighted claude session into a new tab, in the picker and the library | `alt+shift+b` | `shift+cmd+d` | `ctrl+k` |
| `session-copy-id` | copy the highlighted session's id, in the picker and the library | `alt+shift+c` | `shift+cmd+c` | `ctrl+shift+c` |
| `session-copy-path` | copy the highlighted session's transcript path, in the picker and the library | `alt+shift+p` | `alt+cmd+c` | `ctrl+l` |

## While agents work

**Start with a task.** In the new tab dialog, `alt+t` jumps to the task field: a new claude or codex tab starts working on it right away. On Windows a task with a quote, a line break or one of `% & | < > ^ ( )` would change on its way to an npm install of the CLI, so kennel starts the tab without it and types it in once the agent first says it is free.

**Queue the next message.** `alt+a` writes a tab's next message while its agent is still busy, and kennel types it in the moment the agent finishes its turn. If that turn ends on the usage limit, the message waits and goes in when the limit resets. Pressing `enter`, backspace, `esc` or `ctrl+c` in the tab while it works turns the message back into a draft (`alt+a` to edit it).

**Continue after the limit resets.** A tab stopped by the usage limit shows "Continue at 3:40pm" over its pane. Click it and kennel types continue once the limit resets; typing into the tab cancels it. Settings › "Continue tabs when the limit resets" does this for every stopped tab. After the laptop wakes from sleep, kennel waits 20 seconds for the network first.

**See who needs you, and for how long.** Rows show how long a tab has waited on you or been working. The inbox (`alt+i`, or the icon in the sidebar header) lists every finish, question, failure, exit and auto-sleep across tabs, one row per tab and kind, newest first; `enter` goes to the tab. Coming back after ten minutes or more away, one toast sums up what happened.

**See what a waiting agent asks.** When a claude tab starts waiting on you, kennel reads the end of its transcript for the tool call it waits on, and the row's second line, the inbox and the notification say what it is: "Run git push --force" on the row and "claude wants to run git push --force" in the notification, "Edit src/auth.rs", "Asks: Postgres or SQLite?", "Approve its plan", or the name of an MCP tool. A file inside the tab's folder is named from there. Anything that looks like a key, a token or a password in a command is masked, by its pattern, so other private arguments show as written. kennel says it only when the transcript is clear: a single open call, of a tool that asks, written in the last minute. Otherwise (two calls at once, a subagent asking, a line still being written, a codex tab) the row and the notification say "waiting on you" as before. You still answer in the tab itself. The notification waits for that read, and for one more a third of a second later when the first finds nothing; a tab that stops waiting in that time gets no notification. Like any notification, your system may show it on the lock screen.

**Reminders and snooze.** A tab that has waited on you for 20 minutes sends one more notification, once per wait, saying what the agent asks when kennel knows: "claude has waited 20 min: Run git push --force". Like every notification, it never comes for the tab you are looking at, and a wait you have switched to the tab during gets none. Settings › "Remind me of a tab still waiting after" sets 10, 20 or 30 minutes, or off. To put a tab off, snooze it from its menu (for 30 min, for 1 hour, or until I open it), with `s` on its row in the inbox, or with `alt+shift+s` on the open tab, which steps through the three and then off. A snoozed tab is passed by `alt+u`, sends no notifications and stays out of the summary you get coming back, and its row says "snoozed till 15:40" (or "snoozed till opened") in place of its timer. Its brake's notification still comes, since that is about your plan's limit. A snooze for a time ends by itself, and a waiting tab then gets its reminder if it has waited long enough; "until I open it" ends when you switch to the tab. Snoozes are kept in memory only, so quitting or restarting kennel clears them.

**Turns kennel stopped in the middle.** A turn in progress lives in the agent's process, so when kennel quits, crashes or the machine goes down, the turn stops; the tab and its session come back as always. kennel keeps a note of which claude tabs were working or waiting on you (`mid-turn.json` in the state folder, written whenever that changes, left as it is when kennel quits, and read and removed at the next start). At start it reads the end of each one's transcript, and a turn the transcript shows unfinished (a tool still running, or your prompt or a tool's output with no answer after it) gets "Cut off while running cargo test" or "Cut off mid-turn" on its row, an inbox entry, and one toast: "2 tabs cut off. When kennel stopped, api was running cargo test and web was editing auth.ts". A tab that was waiting on you to allow a call says so, "Cut off while asking to run git push", since that call never ran. The toast stays until you take it or close it: no timer and no newer toast sends it away. Its "Continue them" wakes those tabs and types continue into each once claude says it is free, with its first status report. A tab that comes back waiting on you, or working by itself, gets nothing, and so does one you have typed into since kennel started, before the click or after it; a tab whose agent hasn't said anything 1.5 s after it first draws gets continue typed without enter, and a toast says to press enter there. A tab its brake holds is left asleep or stopped, and a toast says its brake holds it. So is a tab with a brake kennel can't check yet, as it has no recent share of the 5-hour window for it: shares are read only while an agent works, so right after a start that is most tabs with a brake, and a toast says so. Idle and sleeping tabs (a turn you stopped with `esc` or `/exit`, a sleep or the brake), turns the transcript shows ended, turns waiting on your answer to a question or a plan, and anything unclear are never offered. Codex tabs are not offered yet. The row's line, whose tooltip says to type continue there yourself, goes once the agent works again.

**Keep the computer awake.** While a tab works, kennel asks the system not to suspend on its own (the screen still locks, and closing the lid still sleeps). A tab that says it is working but has printed nothing for 20 minutes stops holding it. Turn it off in settings.

**Where sleeping tabs stopped.** A sleeping tab's card shows its last screen, dimmed, so after a restart you can see what each agent was doing before you wake it. Waking the tab, or opening kennel on it, keeps that screen in the pane, a little dimmed and with a "Starting" badge, for at most 2.5 s, printed or not. It gives way sooner when the live terminal has filled about as many rows as the old screen had (half the pane at most) and then printed nothing for 0.7 s, or ends a synchronized update with something drawn, or when the program starts working or asks you something; then the live terminal fades in over it. A click on the pane or a key brings the live terminal in at once, and that first key is not sent, so a key meant for the old screen (a "1" for a question on it, say) never reaches the new program; a paste or a dropped file then is not sent either. A program that exits on start shows its error at once. A screen kept at another window size sits at the top left as it was. The screens live in `screens/` in the state folder until the tab wakes or closes; Settings › "Show where sleeping tabs stopped" turns this off and deletes them.

**Notes and pins.** `alt+shift+e` gives a tab a one-line note, shown on its row, over its pane and on its card. "Pin to the top" in the tab menu keeps a tab above the folders.

**Folders.** A folder groups tabs, and can give them their own environment (a second claude or codex account). Drag a folder anywhere a tab can go: above or below another folder, between tabs that are in no folder, first or last; the line shows where it lands, and the order is kept in `tabs.json`. Drop it on another folder's header to put it inside, and drag it out, or pick "Take out of the folder" in its menu, to bring it back out. The top third of a folder's header drops a folder right above it, beside it, instead of inside it, and so does a tab over a top-level folder's header, which leaves it in no folder. A folder's tabs sit right under its header, then the folders inside it, each a step further in. Folding a folder hides everything in it, and its count and status are for every tab in it, the inner folders' too. A folder inside another starts its tabs with the outer folder's environment, its own on top. "Move up" and "Move down" in a folder's menu move it past one row at the top level, or past one folder inside another. Deleting a folder keeps what was in it where it was: its tabs and the folders inside it move into the folder holding it, or take its place. A kennel from before this shows every folder at the top and the tabs in no folder after them.

**Several tabs at once.** `ctrl+click` tabs in the sidebar (`⌘-click` on a Mac) to select them, and `shift+click` to select every row from the one you clicked last. Selected rows get an accent edge, and "3 selected" takes the awake count's place at the top of the sidebar until `esc`, a plain click on a tab or a click in the pane clears them. Drag any of them and they all move, in order: into a folder, out of one, or to a new place in the list. The tab menu on a selected row acts on all of them: sleep, wake, close, move to a folder or take out of one. So do the keys while they are selected: `alt+z` sleeps them, `enter` wakes them and `alt+w` closes them, asking once when any is running, and starting on "Keep them" when an agent among them is working or waiting on you. One toast says they closed, and its undo reopens them all.

**Files and images in the output.** Click a path with a line number (`src/main.rs:42:7`) in any tab to open it in your editor at that spot: kennel uses Settings › "Open files in", else `$VISUAL` or `$EDITOR`, else the first editor it finds. Terminal editors open in a new tab, with your shell there once the editor quits; on Linux and macOS `/bin/sh` starts the editor with the file as an argument, so nothing about the file's name is read by a shell, and on Windows the line is typed into the shell, quoted for it as dropped files are. Plain file names need `ctrl+click` (`⌘-click` on a Mac, as are links in programs that use the mouse), so a double-click still selects them, and `shift+click` always selects. A program's link to a `file://` address opens the same way as a plain file name, and its card names the file, since the link's text may say something else; a link to a folder, or to no file at all (`file://host/`, `file:///`), opens nothing. Hover an image path, or Claude's `[Image #2]`, to see a preview; click it, or press `alt+shift+i`, for a quick look where the arrows step through the tab's images. Pasted images are read from Claude's session file, never changed.

**Flicker and scroll jumps.** From time to time Claude Code redraws its whole screen: it clears the screen and the scrollback (`CSI 2 J`, `CSI 3 J`) and prints its transcript again. What kennel's terminal does about that, and what it doesn't:

- It supports synchronized output (mode 2026) and says so when a program asks. A redraw a program wraps in it shows only once it is complete, so no half-drawn frame is ever drawn; if the end never comes, kennel shows what arrived after 150 ms. Whether a redraw is wrapped is up to the program: kennel can't make claude do it, and it hasn't been checked which claude versions do.
- Reading back while it redraws: the terminal kennel builds on puts a scrolled-back view at the bottom when the scrollback is cleared, which throws you to the end mid-read. kennel notes the lines at the top of your view first, and when the same lines come back in the redraw it scrolls to them, so you stay where you were, with "New output" below. Tested with a stand-in that redraws like claude, in one piece, in pieces down to a byte at a time, and synchronized. If the lines don't come back within 2 seconds (after `/clear`, say), the view stays at the bottom; your own scroll or typing ends the wait. The view never jumps to the top of the history.
- Resizing the window: each new size a program hears is a SIGWINCH, and claude redraws its whole screen for every one, which can leave half-drawn copies in its scrollback. So while you drag the window's edge, the open tab's text follows at once, but its program hears a new size at most every 100 ms, and the last one when you stop. Hearing only at the end may be worse: claude may erase its last frame by counting lines at the width it knows, so a long drag at the old width could garble its screen; that hasn't been checked. Tabs out of sight keep their size until you go to them, so awake agents you can't see don't redraw on every frame. The timing is tested with a stand-in agent in a real terminal that logs each size it hears: a 60 frame drag gives it the first size at once and then no more than one for each 100 ms the drag took, the last one right, and sending every frame gives it 20 or more. The timing code also tells a tab's program the new size at once when the tab comes back into view within 100 ms of its last one. Not checked yet: that tabs out of sight really hear nothing during a drag, and that going back to a tab tells its program at once (kennel's code that drives both, `came_into_view` among it, has no test), a real drag on a screen with claude busy, and switching tabs after one. On Windows the same code sends the sizes to ConPTY; it hasn't been tested there yet.
- Not fixed: a redraw that isn't synchronized and reaches kennel in several reads can still show a part-drawn frame, and while you read back the bottom can show for that frame before the view returns.
## Undo what an agent did

An agent can delete a folder, run `git reset --hard` or `git clean -fdx`, or empty a file, and kennel can bring the files back, whatever did it. When an agent tab starts or wakes, when its agent goes to work, and every 5 minutes while it keeps working, kennel keeps a copy of the tab's folder in its own store. A copy that would change nothing isn't kept. It needs no git: a folder that isn't a repository works the same.

**The timeline.** `alt+shift+u`, "Undo changes…" in the tab menu, or the key sheet opens the tab's timeline: every copy of its folder, newest first, with when it was taken, which tab and agent was about to work ("Before claude in api-fix went to work"), and what changed in the folder since ("1 changed · 3 deleted · 1 new"). Pick a copy with `up` / `down` or a click, and the right side lists the files that differ now; deleted ones are marked in red, and of a folder deleted whole the first thousand are named and the rest counted. Tick files to restore only those, or restore everything. "Also remove files that are new since" also takes away files the copy didn't have. `enter` shows exactly what the restore will do (put back, brought back, removed, and anything it leaves as it is and why), and `enter` again does it. A toast says how many files came back, and its Undo puts back what the restore replaced.

**What a restore never does.** Before it writes anything, kennel keeps a copy of every file it is about to replace or remove, ignored and big ones too, so the restore can itself be undone, from the toast or from the timeline, where it shows as "Before a restore". New contents are written beside each file, synced and renamed over it, so a file is never half written. If kennel is stopped in the middle, it finishes the restore the next time it starts and says so. It never goes through a link out of the folder; a link comes back as a link, a read-only file as read-only, and a folder full of files where the copy had a file is left alone and listed. Removing only ever takes files the copies would keep, never ones git ignores. On a disk that ignores case (macOS and Windows), a file renamed only in its case comes back under its old name, and a folder renamed only in its case keeps its new name, with its files put back in it; that is tested on Linux on a folder that ignores case, not on a Mac or a PC yet. A restore can't stop an agent that is still at work in the folder, and what it writes while the restore runs may be lost, so the preview says to stop it first. A folder an agent deleted whole comes back too.

**What it covers.** The files and links under the tab's folder that git doesn't ignore: `.gitignore`, `.ignore`, `.git/info/exclude` and your global excludes count, read as git reads them, so a repository inside the folder keeps its own rules. Not covered: `.git` folders, files over 50 MB (the timeline lists them under "Not kept"), what Settings › Undo › "Leave out" names (`node_modules/`, `.venv/` and `__pycache__/` to start with), databases or anything else outside the tab's folder, a folder with more than 300,000 files, and never your whole home folder or a whole disk. Plain shell tabs take no copies of their own; their timeline shows the copies other tabs took of the same folder.

**Room.** Each folder's copies share every file's contents, kept once and compressed, so a copy of a big project that changed three files costs those three files. All copies from the last 2 hours stay, then one an hour for a day, one a day for a week, and one a week after that; a restore's own copy, and the copy from each time a tab started or its agent went to work, stay a day, so the folder as an overnight run found it is still there in the morning. Past Settings › Undo › "Room for each folder's copies" (2 GB to start with, 500 MB to 10 GB), the oldest go. A small file still takes a whole 4 KB block on the disk, which the count includes. While less than 1 GB is free on the disk kennel's state folder is on, it keeps no new copy and says so once, so the copies never fill a disk your agents write to; a restore still keeps its own. Settings › Undo turns it off, and clears every copy.

A copy that fails (a full disk, say) says so once in a toast; the agent goes on as usual. The copies are taken one at a time, on a thread of their own at a low priority, while the agent runs: the first copy of a big folder takes seconds, and what an agent changes in those seconds may be missing from it. A copy that had to wait for another one says "While claude in api-fix worked", not "Before". Measured on Linux with the store on an NVMe disk: a first copy of a 185 MB project of 18,770 files took 4.9 s and 140 MB, and a later one with nothing changed 0.3 s. With the store in memory, a generated project of 100,000 small files took 5.5 s and 450 MB at first, 1.3 s after, and 5.4 s to bring back 31,001 files after an `rm -rf`, and as long again to undo that. The timeline of 61 copies of a 50,000-file project, also in memory, read in 1.1 s, and in 0.5 s after an `rm -rf` of all of it.

## Git branches and worktrees

A tab whose folder is in a git checkout shows its branch on the second line of its row, before the path, and the path gives way when the sidebar is narrow. A detached checkout shows the commit's short sha. kennel reads the branch from the files git keeps (`.git/HEAD`, and for a worktree the folder its `.git` file points to) without running git, every few seconds while the window shows and when you switch tabs, so a `git switch` in a terminal shows up shortly after.

To give a tab a checkout of its own, open the new tab dialog on a folder inside a git checkout and tick "In a new worktree" (`alt+b`). Name the branch or keep the short name it suggests. kennel runs `git worktree add -b BRANCH PATH HEAD` in that folder, so the new branch starts from whatever the folder has checked out; uncommitted changes stay where they are. The worktree goes in a folder beside the clone named after it, `~/Coding/api.worktrees/fix-login` for branch `fix/login` of `~/Coding/api`: outside the clone, so its `git status` stays clean, and easy to find. A worktree made from a worktree goes beside the clone too. The tab starts in the same subfolder you picked, and if git refuses (the branch exists, the folder isn't there), its message shows under the branch field. "New tab in a worktree…" in a tab's menu opens the dialog the same way, running what that tab runs. A submodule gets neither: a worktree beside it would land inside the parent repository.

kennel never deletes a worktree by itself: closing its tab leaves it on disk. For a tab in a worktree, "Remove worktree..." in its menu runs `git worktree remove` after asking. git refuses while a tracked file in it is modified or a file is untracked, and kennel shows its message; the branch stays. Ignored files don't stop it: a `.env`, `node_modules` or build output in the worktree is deleted with the folder, so copy out what you want to keep first. It is greyed out while a tab in that worktree is running. Tabs in a removed worktree stay in the sidebar, and say so when they can't start.

## Who wrote this line

`alt+shift+y` (`ctrl+shift+j` on Windows, `cmd+y` on a Mac), a right click on a file path a tab printed ("Who wrote this?" in its menu), or a click on a file under "Files changed" in the session library opens "Who wrote this?". Type a few letters of a file's path to find it in the open tab's project (files git ignores and hidden ones are left out, and with nothing typed the newest come first), or paste a path, with `:LINE` after it for that line (or `:LINE:COLUMN`, as compilers print it). A file dropped on it opens too.

It reads the Claude and Codex sessions that worked in that project, the same way `kennel-desktop why` does (see [which agent wrote this line](#which-agent-wrote-this-line)), and shows the file's lines in runs, each under the session that wrote it: the agent, how long ago, how sure kennel is (Exact or Likely) and what you had asked it. Lines no session kennel can see wrote say so, and so does text several sessions wrote, which kennel won't guess between, and text from a session whose transcripts kennel can't fully read ("claude 3.0.1 transcripts aren't fully read yet, so kennel won't guess"; see [transcripts kennel hasn't checked](#transcripts-kennel-hasnt-checked)), which the list beside the lines also says above the sessions. Beside them are the sessions that worked on the file, the latest first, and under them "Removed or changed here": what sessions took out at the line you asked about that the file no longer has, as `why --was` finds it ("claude removed 2 lines above line 12", or "claude changed 1 line at line 12" when it put others in their place, with how long ago, how sure, what you had asked and the first line taken out), or "Removed or changed in this file" for all of it when you asked about no line. A click on one opens that session as a click on a session above it does, with "Why did you change src/app.rs?" to ask; one kennel isn't sure of opens none. The line you asked about is highlighted, and its run is picked when a session wrote it (when none did, nothing is picked until you pick a run). `up` and `down` move between the runs a session wrote, and `enter` (or a click on a run's heading, or on a session beside them) opens that session: the tab that has it, woken if it sleeps, or a new tab that resumes it. A toast then offers "Ask why", which types "Why did you write src/app.rs:42?" into the agent's prompt without sending it, and only into a tab that still has that session (not one whose conversation was cleared since). A tab that is still starting gets it a moment after its program is up, and one waiting on a question of its own gets nothing, since what kennel types could answer that question.

The first lookup in a project reads every transcript that may have edited it, off to the side, counting them as it goes; closing it or going to another file stops that read, and what it had read is kept. What they said stays in memory until kennel quits, so a later lookup reads only what was written since; the footer says how long each one took. Measured in a release build on a laptop, for a project 20 sessions with their agents worked on (311 transcripts, 1.6 GB, already in the system's file cache): 2.5 s the first time, 0.06 to 0.2 s for the next lookups in it, and about 100 MB of memory for what was kept. That was measured before "Removed or changed here" was added. Working that out comes from the same replay of the edits as who wrote each line. On generated transcripts in a release build on a Mac that was busy with other builds, the best of five lookups in each of two runs, it added up to 198 ms to a lookup of a file of 834 lines with 2,000 edits or of 19,934 lines with 200, each edit changing 3 lines, and 24 to 155 ms to files of 5,000 and 20,000 lines with 40 to 150 edits that each changed 500 to 5,000 lines spread through them (`many_scattered_edits_bench` in `src/edits.rs`); it hasn't been timed on a real history yet. Files over 4 MB aren't read line by line.

## Keyboard hints

`alt+h` (`shift+cmd+j` on a Mac, `ctrl+shift+;` on Windows) puts a one- or two-letter label on every file path (`src/foo.rs:42`, `./a/b.ts:10:5`, `C:\x\main.rs:7`), URL, git hash (7 to 40 hex digits, lowercase, as git prints them) and session id (a UUID, as Claude and Codex name their sessions) in view, including ones that wrap onto the next row. The shortest labels go to what is nearest the prompt. Typing a label opens that target: a path in your editor at its line, the same way a click does (a `file://` link opens as the path it names), a URL in your browser, and a session id in the tab that runs it (for claude, also the tab that went on from it after `/clear`). A hash is copied, and so is a session id kennel finds no tab for. Hold `shift` on a label's key to copy the target as it is written instead, and press `w` first to open "Who wrote this?" at that file and line. `backspace` takes back a key, and `esc` or `alt+h` again puts the labels away.

Until you pick one or press `esc`, the keys you type go to the labels and never to the program in the tab. kennel's own keys still work. `ctrl+c` and `ctrl+d` put the labels away without reaching the program, so they never interrupt an agent's turn, and any other key with `ctrl`, `alt` or `cmd` puts the labels away and goes to the program as usual. The labels are worked out once, when you press the key, and stay while the program draws elsewhere on the screen; once the text under any of them changes (new output that scrolls the screen, say), or you scroll or resize the pane, they go away, so a label never opens or copies something other than what it sits on. A path is looked up on disk only once you pick it, and one that isn't there says so.

## The session library

`alt+shift+g` (or the clock button at the bottom of the sidebar, or `alt+shift+g` in the picker, which takes what you typed along) opens every claude and codex session on this machine on one page. They are grouped by project, the one you worked in last first, or with `alt+d` by day: today, yesterday, this week and older. A project is a git repository with its subfolders and worktrees (a row run in one of those names it), or a folder outside git. Until you type or narrow to one project, each project lists its newest 5 and a "12 more in api" line that lists them all. Each row has the session's title, its agent, when it was last written (the time today and yesterday, the weekday this week and the date before that in the day view), how many prompts you typed and about how long it was worked on (the time between its messages, leaving out breaks over 15 minutes), and "Open" when a tab has it. Typing filters by title and folder; `tab` searches inside what was said, as in the picker. `alt+f` keeps only the selected session's project and `alt+c` steps through every agent, claude only and codex only; `esc` clears what you typed, then those, then closes.

Beside the list, the selected session shows what it did: its first prompt (as the title, when the title was cut from it), your last two prompts with the agent's last answer to each (text only: tool output, thinking and what the agent said between tool calls are left out, and so is what Claude Code writes in the agent's place, such as its usage limit message, so a session that stopped at its limit shows the agent's last real answer), the files its edits touched with how often, and the commands it ran, the latest first. Codex patches count as edits however they were sent, through its patch tool or its shell. `enter` (or a double-click, or the button) opens it in a tab, goes to the tab that already has it, or wakes that tab; a session never gets a second tab. A session whose folder was deleted says "Folder gone" and doesn't start, since claude and codex resume a session in its own folder. Under the button, "Fork" (claude sessions only), "Copy id" and "Copy path" do what their keys do in the picker (see below).

The list is the one the picker reads, so it shows at once when the picker or the welcome has read it before; the first time after kennel starts, the sessions are read from disk first, as in the picker. What a session did is read from its transcript only for the rows in view and the one selected, off to the side, and kept in memory until kennel quits (for the last 1,000 sessions read); a transcript over 16 MB is read once you select it, a read you move past stops, and of one over 256 MB only the start and the last 256 MB are read. Nothing is written anywhere.

### The picker's preview

Under the picker's list (`alt+g`), the highlighted session shows where it stopped: its first prompt and its last four messages, yours and the agent's last words in each turn, one plain line each, cut at the edge. Tool output, thinking and Claude Code's own messages, such as its usage limit message, are left out, as in the library. The transcript is read when the highlight lands on it, off to the side: only its start, up to the first prompt, and its last 2 MB, so a huge one costs no more than a short one. What was read stays in memory until the picker closes and is read again if the session was written to since; nothing is written anywhere. A closed tab that ran a session previews that session; a closed shell tab has nothing to show.

`alt+shift+c` copies the highlighted session's id, the one `claude --resume` and `codex resume` take, and `alt+shift+p` the path of its transcript, for a bug report or another terminal. The library has the same keys, and both have the same buttons.

### Forking a session

`alt+shift+b` in the picker or the library (or "Fork") opens a new tab with a copy of a claude session's conversation, to try a second approach from the same point without touching the first: `claude --resume <id> --fork-session --session-id <new id>`. kennel picks the new id itself and keeps the original's id in `tabs.json` until claude has written the fork's own transcript: until then, waking the tab, after a restart or from the recently closed list too, forks again, and after that it resumes the fork. It never resumes the original in the fork's tab. The original is only read; its own tab, if it has one, goes on as it was. The new tab sits where opening the session would put it, so it runs with the same account, and its note says "Forked from" and the session's title. A session another terminal wrote to in the last 2 minutes asks first, as opening it would; the fork starts from what it has written so far. kennel forks claude sessions only. It relies on claude taking `--session-id` together with `--fork-session`; that has not yet been tried with a real claude session.

### Continue in another agent or account

When a claude tab stops at its usage limit, or you want a second opinion, `alt+shift+n` (or "Continue in…" in the tab menu, beside "Fork" in the library, `alt+shift+n` on the highlighted session in the picker, or on the toast that says the tab stopped at its limit) opens the new tab dialog in the session's project with everything filled in: a codex tab beside a claude session (and a claude tab beside a codex one), or the agent on another account, one place for each folder whose environment sets its own `CLAUDE_CONFIG_DIR` or `CODEX_HOME`. "Continue in" lists them, only the ones whose agent is on the PATH its tab would get (the folder's own `PATH` when its environment sets one, else kennel's); the toast shows only when there is one. The new tab starts in the session's own folder, never in a new worktree, so it finds the edits the session left uncommitted; the dialog doesn't offer one. The task is already written, from the session's transcript: what it was asked first and last, the agent's last answer, the files it edited most (named from the project folder), its last commands, the branch, and the transcript's path with "read it for detail". Anything in that text that looks like a key, a token or a password is masked, and it stays under 1,500 characters. Only the text is masked: the transcript it names is not, so a key you pasted into the session reaches the new agent, and its provider, if it reads the transcript. You see it, and can change it, before anything starts; `enter` opens the tab and `shift+enter` makes a new line. The new tab runs the real CLI with that text as its first prompt, the way a task you type in the dialog goes in; nothing is copied or converted, and the transcript is only read. On Windows, where an npm install of the CLI would change a quote or a line break on its way in, kennel types the text into the tab once the agent says it is ready instead. Once the new tab takes the task, the tab that had the session no longer continues on its own at the reset (with Settings' "Continue tabs when the limit resets" on, or a message queued for it), so two agents don't work the same task in the same folder: its mark in the pane header still says "Continue at 3:40pm", and a click on it arms it again. Tested on Claude and Codex fixture transcripts without a screen; a real codex reading a claude transcript's path has not been tried yet.

### Pick up where you left off

When kennel starts and you worked in sessions yesterday (or since kennel last ran, if that was earlier, up to a week back) that no tab has, it offers them once: "Yesterday you worked in 4 sessions". `enter` brings back the ones it lists (the newest 6) as sleeping tabs after the one you are on, which stays in front, so nothing starts until you go to one, and the toast's "Undo" takes them back; `p` opens the library by day on the newest of them; `esc` leaves them. It shows at most once a day, never on a first run (the welcome lists your newest sessions then) and never without tabs. Keys meant for a terminal never answer it: it doesn't show once you have typed something (it offers again the next time kennel starts), it waits while the window is in the background until you come to it, and a key pressed in the first moment it is up closes it and goes on to the terminal. Sessions still being written somewhere else, ones whose tab you closed after their last message, ones whose folder is gone, and ones a program ran with nobody typing (`claude -p`, `codex exec`, the agent SDKs) are left out. Settings › Tabs › "Offer yesterday's sessions when kennel starts" turns it off. kennel remembers when it last ran and the day it last offered in `desktop.json`.

## Searching inside sessions

The picker (`alt+g`) filters by title and folder. Press `tab` in it, or click "Search inside" at the bottom, to search what was said in every claude and codex session instead, for every account kennel knows (its own, and each folder's `CLAUDE_CONFIG_DIR` / `CODEX_HOME`). Each matching session gets a row with its title, folder and age and a line of the message around the match, newest first, and `enter` opens it like any other picker row. `tab` again goes back to titles.

The same search looks through what your tabs printed: a dev server, a test run, a shell. Those lines come first, under "In your tabs", above the sessions, as the tab's name and the row the line is on, counted from the top of its scrollback ("web dev · line 4,210"), with the line around the match under it. `enter` goes to that tab with its find bar open on that match. An awake tab is searched in its scrollback (2,000 lines) and screen, newest first; a sleeping tab only in the last screen it kept (when "Show where sleeping tabs stopped" is on in settings), and `enter` goes to it without opening the find bar, since its last screen is a picture under its card. A tab whose program has finished is not searched: its terminal is gone once it exits. At most 3 lines come from each tab, a line that wraps counts once, and 30 in all. The query is matched as written, ignoring case, like the sessions; the search runs only while the picker is open, each time you stop typing, and never while kennel is idle.

Only what you typed and what the agent wrote back is searched: tool calls and their output, thinking, pasted images and the lines claude adds to your messages are left out. The query is matched as written, ignoring case, so `fix the login` finds those three words in a row. The first search reads the transcripts, which can take a few seconds with gigabytes of them, and rows show up, newest first, as the sessions are read; the text stays in memory until the picker closes, so later searches take milliseconds, and of a transcript that grew since only what it added is read, so what a running session just said is found. kennel never writes or caches any of it on disk. At most 200 sessions are listed, the newest that matched, and only the last 256 MB of a transcript is read, so in a huge one the newest messages are the ones searched. The text kept for all sessions together stops at 256 MB; past that the newest sessions that fit are searched, a session started while the picker is open takes the place of the oldest one kept, and the count says how many were searched ("3 of the newest 1145 sessions said it").

## Other coding agents

Besides claude, codex and your shell, a tab can run any coding agent CLI. kennel knows 30 of them, and the new tab dialog (`alt+n`) offers every one whose command is on your PATH, with no setup: opencode, gemini, grok, agy (Google Antigravity), cursor, copilot, kimi, amp, droid, kilo, crush, qwen, pi, omp, devin, hermes, goose, cline, openhands, kiro, codewhale, openclaude, qoder, vibe, auggie, command-code, maki, fx, rovodev and aider. The dialog keeps one row of four whatever you have installed: claude, codex, a shell, and the agent you opened a tab with last (the first one found until you have). The rest are under "More agents (N)" below the row (`alt+m`): type to filter them by name or command, `up` / `down` to move and `enter` to pick, and each says what waking its tab does. The one you pick takes the row's fourth place. `ctrl+1` to `ctrl+4`, the keys for tabs one to four, pick from the row while the dialog is open. Opening a tab with one adds it to your agents, where settings (`ctrl+,`, under "Agents") lets you change it. You can also add your own there, with a name, the command that starts a new session, an optional command that resumes, and a mark (`bot`, `cpu`, `star`, `terminal`, `globe`, or up to two characters). "New tabs run" in settings can start on any of them.

kennel can't learn another CLI's session ids, so waking a tab runs the agent's resume command in the tab's folder, which is the CLI's own "continue the latest session" flag (`opencode --continue`, `gemini --resume`, `kimi --continue` and so on). The dialog says under the choice what waking does. A preset gets a resume only where that CLI's docs say its latest session is this folder's (directory, workspace or project), as gemini, pi, crush, grok, agy, kimi, kilo, devin and most of the newer ones do; aider reads its history from a file in the folder; opencode and qwen only say "the most recent", so with tabs of one of them in several folders, check that each wakes into its own. The others get no resume and start a new session when their tab wakes: cursor and copilot, whose docs read as the latest session anywhere; droid, goose, openhands, qoder, vibe and auggie, whose docs don't say where; and amp and cline, which continue only by an id. Two tabs of one agent in the same folder continue the same latest session. The commands were checked against each CLI's own docs on 2026-10-19 (the doc for each is cited in `src/agents.rs`).

The agents live in `agents.json` next to `tabs.json`, small enough to edit by hand. kennel reads it again when you open settings or the new tab dialog, so an edit made while it runs is kept:

```json
{ "agents": [ { "name": "opencode", "command": "opencode", "resume": "opencode --continue" } ] }
```

A tab running an agent is saved with provider `shell` plus the agent's name, so an older kennel opens a shell in that folder instead of refusing the file. If you remove an agent, its tabs stay and say so when they next start.

### Status without a report

Claude and Codex tell the terminal when they work, finish and wait on you, and kennel shows exactly that. Many other agent CLIs don't, so for an agent tab kennel reads the signs any terminal program gives, and never the words on its screen:

- **Waiting on you**: the agent rings the terminal bell, or asks the terminal for a desktop notification (OSC 9, OSC 777 `notify` or OSC 99). A bell less than 0.3 seconds after a key you pressed is the program complaining about that key and doesn't count; a notification always does. The tab waits until you type into it, or click in it when the program takes the mouse, whatever the program draws in the meantime.
- **Working**: output that starts within 5 seconds of your last key and keeps coming for 2 seconds, each piece less than 0.4 seconds after the last, the way a spinner draws its frames. Output in the 0.3 seconds after anything kennel sent it (your keys, a paste, a click, the window resizing) is the program answering that, and doesn't count. A cursor the program blinks by redrawing it, a redraw, a short reply or an animation that starts on its own never add up to work.
- **Finished**: the frames stop for 5 seconds. You get a notification while you're elsewhere and an inbox row, as for claude and codex. A question the agent asks without ringing its bell, like an allow or deny menu, stops its spinner too, so it shows as finished, not waiting on you.
- That is why a queued message (`alt+a`) never goes in at such a finish: `enter` on a menu picks an answer. When the frames stop, the message becomes a draft again, there for you in the composer. A bell can be a question or the end of a turn, and kennel can't tell which either, so once you answer the tab the message is a draft again too. A queued message goes in by itself only after a turn the agent reported finishing.
- A program whose frames are still coming when you type while it isn't working animates while it waits for you, so from then on it gets no status from its output, only from its bell and notifications. One whose animation starts right as its work ends, with no pause, reads as working until the animation stops.
- A shell tab waits on you only when a command sends a notification, so a long one can call you (`make; printf '\e]9;built\a'`). Its bells don't count, since a shell rings for a completion with nothing to complete, and neither does its output: a server's log isn't an agent's turn. That holds for an agent you start by hand in a shell tab too: one set to send its notifications to the terminal (OSC 9) leaves the shell tab waiting on you until you type, which also keeps it from sleeping. That hasn't been tried with a real agent CLI yet.
- The first status report from a program in an agent tab (claude's or codex's kind) ends all of this for that tab until it restarts: what the program says wins. A shell tab still hears notifications after one.

Hover a tab's mark to see where kennel read it: "Waiting on you, from its bell", "Waiting on you, from its notification" or "Working, from its output". Undo's copy at the start of such a turn says "While (agent) worked", since kennel learns of the turn only seconds after it began, and it is kept like the copies taken while an agent works; the copy from when the tab started is kept a day. kennel answers no notification query (OSC 99 `p=?`), so an agent that asks first may ring the bell instead.

So far this has been tried with a stand-in agent in a real terminal, not with each agent preset.

## Accounts per folder

Right-click a folder and choose "Folder environment..." to give its tabs extra variables, one `KEY=VALUE` per line (a leading `~` is your home, nothing else is expanded). Tabs in the folder start with them; running tabs keep theirs until they start again. That is how a folder becomes a second account:

```sh
CLAUDE_CONFIG_DIR=~/.claude-work
CODEX_HOME=~/.codex-work
```

Everything kennel reads about sessions follows those two variables, from its own environment and from the folder: resuming, tab titles, finding a new codex session, and the picker, which lists every account's sessions and opens each one in a folder of its account.

## Usage limits

The meter at the foot of the sidebar shows how much of the open tab's account's 5-hour window and week is used ("5h 42%", "Week 91%"; another agent's or a shell's tab shows its folder's Claude account). Hover it for when each resets. It turns porchlight at 80% and flare at 95%, and each window that reaches 80% gets one notification (a toast while you're in kennel). It shows once kennel has heard from the account.

`alt+l`, a click on the meter or the awake count, or "Plan usage" in the tray shows how much of your Claude and Codex plan limits you have used and when each one resets, a block per account (see above), and memory. It closes with `esc` or a click anywhere else, and nothing of it stays on screen. kennel never reads or sends your Claude or Codex login; it shows only what the two CLIs hand out themselves:

- **Claude** passes its 5 hour and weekly limits to its status line command, on Pro and Max plans and once a session has had its first answer. Claude tabs started by kennel get `--settings '{"statusLine": ...}'` on their command line, which runs `kennel-desktop statusline` as the status line of that one claude process. It tells kennel the numbers, then runs your own status line command (from the project's `.claude/settings.local.json` or `.claude/settings.json`, else your user `settings.json`) with the same input and prints what it prints, so claude's bottom bar looks as it did; with no status line of your own it prints nothing. Your settings files are never written. Until a claude tab has reported, kennel shows what Claude Code last cached for itself in `.claude.json` (only that one entry is read), with how old it is.
- Hover a claude tab's status in the pane header for how full its context is and what the session cost so far, at list price.
- **Codex**: when the popover opens, at most every 5 minutes, kennel asks `codex app-server` for the account's limits, the way Codex's own app does (no prompt, nothing goes to a model), and stops it after 15 seconds. If that fails, it shows the newest limits in Codex's session files, with their age.

Turn "Show Claude usage" off in settings and new claude tabs start exactly as they did before. Two things to know with it on: claude hides some of its footer hints (like "esc to interrupt") whenever a status line is set, so if you had none, kennel's claude tabs lose them too; and a status line from managed settings, `disableAllHooks` or `allowManagedHooksOnly` being set, or a folder you haven't trusted yet keeps the bridge from running, so those tabs report nothing (the cached figures still show). Your own status line command runs with `sh -c`, as claude runs hook commands, so an inline command written for bash only may show nothing.

On Windows claude runs status lines with Git Bash, or PowerShell without it, so kennel's claude tabs get kennel's folder at the end of their `PATH` (first only when another `kennel-desktop` would be found before it) and the status line `kennel-desktop statusline` by name, with the settings in a file in kennel's state folder (`statusline\`), and your own status line runs with Git Bash or PowerShell the same way. For Codex's limits kennel starts the `codex.exe` that npm's `codex.cmd` would start, when it finds one. Not yet tried on a Windows PC: whether claude shows the status line when it runs it with PowerShell rather than Git Bash, and whether the mouse pointer flashes busy while claude refreshes it, since `kennel-desktop.exe` is a windowed program.

### Which tab is eating your limit

The popover lists every tab that used something in the window, most first, with about how much of the account's 5-hour window and week it took, and a tab's row says it too once it is 5% or more (`~12%`). kennel works it out from the token counts in the tab's own session files (every session it ran while kennel was up, since `/clear` starts a new one; Claude's usage on each assistant message, counted once per message; Codex's token counts) and the agents a Claude session started, weighs them like list prices (output more than input, cache reads far less, bigger models more), and divides the account's percentage by them over every session of that account in the window, from any terminal. The plans don't publish how they count, so these are estimates. What you use outside this computer (the web, another machine) is in the account's percentage but in no transcript here, which makes a share read high. It can read low too: the account's percentage can be up to 15 minutes old, and a tab's sessions from before kennel last started are not counted. Reading the transcripts happens in the background, only while an agent works or the popover is open: on one machine the first read of the 5-hour window took about half a second (13 transcripts, 380 MB), the first weekly read 5 to 6 seconds (500 transcripts, 3.4 GB), and later reads, which only read what the files gained, 15 to 55 ms. The weekly read never holds up the 5-hour one the brakes go by.

### The brake

Any claude or codex tab can have a brake, from its menu: "Set a brake" › "Stop at 20% of my 5-hour window" (10, 20, 30, 50 or 75%). Settings › Background has one for while you're away: "While you're away, stop any tab past" 10, 25, 50 or 75%, where away means no key or click in kennel for 15 minutes to 2 hours ("You're away after"), or a locked screen where kennel can tell (on Linux, from systemd-logind, for screen lockers that tell it; not yet on macOS or Windows). The lower of a tab's brakes holds.

When a working tab's share reaches its brake, kennel presses `esc`, which stops claude's and codex's turn; if the agent is still working 4 seconds later, kennel puts the tab to sleep. An agent that goes back to work by itself after that (a loop, a scheduled task) is put to sleep at once. Either way the session is kept, and waking the tab resumes it. A notification and an inbox entry say what happened and how much it had used, the row says "Braked", and kennel types no queued message or "continue" into it. Typing into the tab, or waking it, lets it go on until the window starts over; changing its brake starts the brake afresh. A tab whose share is under its brake is never touched.

The brake needs the account's percentage: for Claude from a claude tab's status line (so "Show Claude usage" stays on, on a Pro or Max plan), for Codex from its session files. Until a report from the last 15 minutes is in, the brake waits, and the popover says so under the tab. Claude reports as it works, so its brake checks on every report; a codex tab's is read once a second while it works. A codex tab that has not yet written its session file has no share yet. Nor does a tab whose session comes from a claude or codex version kennel wasn't checked on and has many token counts in a shape kennel doesn't know (see [transcripts kennel hasn't checked](#transcripts-kennel-hasnt-checked)): a share worked out from the part kennel can still read would be too low, so the tab's menu says "Brake at 20% can't measure this tab: claude 3.0.1 transcripts aren't fully read yet" instead, and its own brake and the away brake don't stop it. The reserve below still does, from the account's percentage.

### Looking ahead: the forecast, the reserve and the loop stop

While a tab of an account works, kennel works out the pace of the last 15 minutes from how the account's own 5-hour percentage grew over the reports it got in that time. That percentage counts use everywhere, on the web and other machines too, so use kennel can't see never reads as this computer's pace. If at that pace the 5-hour window runs out before it resets, the meter's 5h figure turns porchlight, and its tooltip and the popover under the 5-hour bar say when: "At this pace it runs out at 15:40, 1 h 20 min before it resets". It is only shown, never acted on. It says nothing until it has 5 minutes of reports from the window it is in and the percentage has grown at least 3 points in them (accounts often report whole percentages, so one point could be a tenth of one). It also says nothing without a percentage from the last 15 minutes, or once no tab of that account works. The forecast is tested only in unit tests so far, not yet against a real window running out.

Two more brakes in Settings › Background, both off unless you turn them on, stop a tab the same way as the others (`esc`, then sleep after 4 seconds if it goes on, session kept, waking resumes it, typing into it lets it go). Turning one off, or changing the reserve, lets go of the tabs it stopped. Both are tested against hand-written transcripts only, not yet against a running claude or codex.

- **Keep the end of the 5-hour window for you** (10, 20 or 30%): once the account has used the rest (80% with 20% kept), kennel stops its tabs working in the background. The tab you're in is never stopped by it, and kennel still types a queued message or "continue" into it: the open tab, while kennel has a window and you're not away ("You're away after"). A tab it stopped in the background that you go to is not put to sleep while you look at it, and gets a queued message or "continue" again while it is the tab you're in. It goes by the account's percentage only, so it needs one from the last 15 minutes, as the brake does. Within 10 points of it, the session files are read once a second while an agent works.
- **Stop a tab stuck in a loop**: when its agent runs the same tool call with the same input (a new description for the same command still counts as the same) and it fails in 8 turns in a row, saying the same each time (a new duration or time in it still counts as the same), kennel stops it. It is read from the end of the tab's session file, and is meant to be hard to set off, since a stop that wasn't needed costs you a turn: any other call in between, a call that works, a failure that says something new, a call that sleeps first (an agent waiting on CI or a server on purpose), a result kennel can't read, anything typed into the session, and the note an `esc` leaves all start the count again, and several calls in one turn count once. An agent that polls something not ready yet without sleeping, and gets the same failure each time, does count. For Codex, a call fails when its output says an exit code other than 0. A Claude subagent's calls are not looked at. Never the tab you're in. Until it stops a tab, a run it sees keeps nothing from that tab: an agent that gave up after 8 failures and went idle before kennel read them still gets its queued message or "continue". Once you take a stopped tab back, that same run is not stopped again; a tab it stopped that goes back to work on something else is left alone, and only one that loops again is put to sleep. The session files are read every 20 seconds while the agent works (more often with a brake on, or near the reserve), and on each Claude status line report, so a loop can run a few more seconds before it stops.

## Memory and idle tabs

Each running tab shows how much memory its program and everything it started use, rounded to two digits ("810 MB", "2.4 GB"): at the end of its row's second line and in the pane header next to its status. Hover the awake count at the top of the sidebar for kennel's own share and all the tabs together, or click it (`alt+l`) to see them next to your usage limits. The figures are read every 5 seconds, only while the window is on screen: on Linux PSS (shared libraries count once) from `/proc`; on macOS the physical footprint, what Activity Monitor shows; on Windows the private working set, what Task Manager shows (on Windows versions too old to report that, the private bytes, which also count what was paged out and can read far higher for node). A daemon a program starts in a session of its own, like `claude daemon run`, outlives the tab, so it isn't counted. On Windows each tab's programs run in a job object that ends all of them when the tab closes or sleeps, and nothing started in a tab can leave it, so there the figure counts every process in it, a daemon too. An app a Windows tab starts (`code .` or `start chrome` when it isn't open already) is in that job as well, and closes with the tab.

A sleeping tab gives all of that back, and waking it resumes the same session. Settings can do it for you: "Put idle tabs to sleep after" never (the default), 15 minutes, 1 hour or 4 hours. `alt+shift+z` does it now for every idle tab and says how much it freed. Either way kennel only sleeps a tab when all of this holds, so nothing you are waiting on is lost:

- it is not the tab you are on, and it has been idle that long (10 seconds for `alt+shift+z`): no status change, no output, and you haven't looked at it;
- its agent is idle, not working or waiting on you (a shell counts as idle unless a notification left it waiting on you);
- nothing in it is still at work: a shell running a build or `sleep 1000`, holding a job in the background (`bun run dev &`) or a stopped one (ctrl+z), or an agent running a command, in the background too, keeps running;
- its processes could be read (if not, kennel doesn't guess), and a new codex tab has found its session id, so waking resumes that session and not your last one;
- it is not armed to continue when its usage limit resets ("Continues at 3:40pm" in its header), which a sleeping tab would miss.

Windows has no process groups or terminal foreground to tell a prompt from a running command, so there a shell tab counts as busy while anything but a shell runs in it, and an agent while any shell runs below it. An agent whose MCP servers start through `cmd /c` never counts as idle there.

A tab put to sleep this way says so on its card, for example "Slept after 1 h idle, frees 810 MB".

With many tabs asleep the sidebar gets long. `alt+shift+h` (or "Hide sleeping tabs" in settings) takes sleeping and exited tabs out of it, and a quiet "3 asleep" under the last tab brings them back with a click. The tab you are on always keeps its row, a tab that couldn't start or that finished while you looked away stays too, and a folder whose tabs all sleep shows its count dimmed. `alt+j` / `alt+k` and `ctrl+1` … `ctrl+9` skip hidden tabs like they skip a folded folder's, and `ctrl+shift+k` still finds them. kennel remembers the choice in `desktop.json`.

## Numbers

Measured on one laptop (Fedora 43, i7-14700HX, RTX 4060 Laptop on NVIDIA 580), release build from `packaging/package.sh`'s profile, 5 shell tabs running, with `scripts/bench.sh`. The window was on a headless compositor, not a real screen: weston with Xwayland for X11, KWin's virtual output for Wayland. kennel still drew on the NVIDIA GPU there (`nvidia-smi` lists it), but how its frames reached that compositor was not checked, so a real screen may differ. Other builds were running on the machine at the same time.

Five sessions on each, each timing several starts and then measuring 60 idle seconds:

| | X11 | Wayland |
|---|---|---|
| first window (median of each session) | 0.45 to 1.2 s | 0.95 to 1.05 s |
| memory, kennel and its 5 shell tabs (PSS) | 157 to 158 MB in the last 3 | 158 to 160 MB in the last 3 |
| video memory (`nvidia-smi`, last 3) | 84 MiB | 85 MiB |
| idle CPU, share of one core | 0.9 to 1.2 % | 0.6 to 0.7 % in 4 of 5 |

- **Memory**: the 5 shells add 4 MB; the rest is kennel. Of 128 MB with one tab, about 60 MB is GPU driver libraries and buffers, 18 MB the binary itself, and 40 MB heap and other anonymous memory (terminal grids, scrollback, fonts, some of it the driver's). PSS counts a shared library once across every process using it, and drops when the system is short of memory and pages get reclaimed: the first two sessions, on a machine short of memory, read 127 and 106 MB on X11 and 43 and 152 MB on Wayland. The 43 MB session also used 3.3 % CPU, which looks like GPUI fell back to drawing in software; that is a guess, nothing recorded it. Compare apps on the same machine at the same time.
- **Idle CPU**: on X11, GPUI (the UI library) wakes about 60 times a second even with nothing to draw; on Wayland it waits for the compositor. kennel itself wakes every 5 seconds to read each tab's memory from `/proc`, and only while the window is on screen.
- **First window** counts from starting the process until the window maps. On Wayland it is timed from a `WAYLAND_DEBUG` log, which slows startup a little.
- **Download**: the binary is 55 MB (already stripped; GPUI and the emoji font are most of it), and the release tarball is a 20 MB `.tar.xz`. Both were measured before release builds were compiled as one codegen unit, which on macOS arm64 took the binary from 26.2 MB to 22.2 MB (9.6 MB zipped on its own; measured with the `mac-test` build, and a Mac binary carries no emoji font).

To measure on your machine, and against another app:

```sh
scripts/bench.sh --bin target/desktop/kennel-desktop     # opens its own kennel, yours is left alone
scripts/bench.sh --other <process>                       # start that app first, with 5 terminals open
scripts/bench.sh --help                                  # what it does, and how
```

`--other` takes the other app's exact process name (`ps -e -o pid,comm` shows it) and measures it as it runs: memory and idle CPU, not its first window. That part has not been tried against a real app yet.

**Your own numbers, in kennel**: Settings › About › Footprint shows kennel's own memory, its share of one core over the last 5 seconds, how long it took from starting to its first frame on screen, and each running tab's memory (its program and everything it started), heaviest first. The figures come from the same reading as the memory on each tab, every 5 seconds while the window is on screen, so the card starts no reading of its own. Memory is PSS on Linux, the physical footprint on macOS (what Activity Monitor shows) and the private working set on Windows (what Task Manager shows), so compare numbers from the same system. "Copy as Markdown" copies the same figures as a table to paste into an issue or a post, with each tab named by its program (claude, codex, shell, or a preset such as opencode), never by its name, since a tab's name is often a project's; an agent you added yourself goes in as "custom agent", since you named it. A figure not read yet says so, never zero. The card passes its tests but has not been tried on a screen yet.

**Hours, not seconds**: `scripts/soak.sh` is for running kennel for hours (8 to start with) with 10 tabs at work and checking it stays the same size. Its tabs run `scripts/soak-agent.sh`, a stand-in that prints what claude prints while it works (status reports, a spinner in synchronized updates, long answers with wide characters, emoji and links, screens cleared and painted again, and the scrollback cleared only every 50 rounds, so it is full for most of the run) and writes a small file each round for undo to copy, so no real agent runs and no plan's limit is used. As each tab opens it checks the run's `tabs.json`, and it stops kennel and fails if a tab runs anything but the stand-in, as tabs would if kennel could not read the run's settings and fell back to claude; stand-ins named `claude` and `codex` go first on the `PATH` kennel starts with too, so such a tab would start one of those, which only leaves a mark for the check. On a Mac that holds only when the script runs in a terminal, which it hands to kennel: a Mac kennel started without one takes the login shell's `PATH`, where the system's folders come first, so a `claude` installed there could start and only the `tabs.json` check stops the run; the script warns when that is so. The self-test tries that check on made-up files; it has not yet met a real kennel. kennel runs from a state folder made for the run, with a made-up `HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME`. Every minute it reads kennel's memory (the same way as above), open files, threads and CPU time into `samples.csv`, and at the end it compares the two halves of the run: it fails when kennel's median memory grew by more than 10% and 20 MB, or its open files or threads climbed. It writes `summary.md`, a Markdown table, and `memory.svg`, a chart of kennel's memory over the run. It is written for Linux and macOS:

```sh
scripts/soak.sh --bin target/desktop/kennel-desktop   # its own kennel; put another window in front of it
scripts/soak.sh --pid PID --hours 2                   # a kennel you started yourself
scripts/soak.sh --dry-run                             # the plan and the files it would write
scripts/soak.sh --self-test                           # a short check of the script, no window
```

The self-test and the dry run have passed on macOS; its Linux side has not run at all, and a full soak has not been run yet on any system, so there are no soak numbers here yet.

**No network**: kennel opens no network connections. Under `strace -f -e trace=socket,connect` a session that opened settings, the session picker and four shell tabs (one of them from `kennel-desktop open`), then quit with `alt+q` and `y`, made only Unix sockets: the X11 display, the D-Bus session bus (portals and notifications), kennel's own socket in its state folder, and the system D-Bus, which the NVIDIA driver connects to. Not one `AF_INET` or `AF_INET6` socket. On Linux the build has no HTTP client: GPUI's is a stub that refuses every request, and the one gpui-kit pulls in is for WebAssembly only. Tabs are another matter: `claude` and `codex` talk to their servers, as they do anywhere. To check it yourself the way it was measured, open only shell tabs in this one; a plain bash and an empty home keep your shell's startup files (a prompt that runs `git fetch`, an auto-update) out of the trace:

```sh
SHELL=/bin/bash HOME=$(mktemp -d) KENNEL_STATE_DIR=$(mktemp -d) \
  strace -f -e trace=socket,connect -o /tmp/kennel.trace kennel-desktop
grep -c 'socket(AF_INET' /tmp/kennel.trace      # 0
```

With your own shell, a line may come from something a tab started. `strace -ff -o /tmp/kennel.trace` writes one file per process; `grep -l 'socket(AF_INET' /tmp/kennel.trace.*` names the ones that opened a network socket, and the `execve` line in each says which program it ran (a file without one is kennel itself or one of its threads).

**Your Claude and Codex config**: kennel reads `~/.claude/projects` and `~/.codex/sessions` (or `CLAUDE_CONFIG_DIR` and `CODEX_HOME`) to list sessions and title tabs, and writes nothing there: every file it writes is in its state folder (`tabs.json`, `desktop.json`, `agents.json`, `lock`, `desktop.sock`). The strace session above, with a fake `~/.claude` holding one session, shows the same: it opened that session file to read it, and wrote only in the state folder (plus the GPU driver's shader cache in `~/.cache`).

## One kennel at a time

Your tabs, names and sessions live in `tabs.json` in the state folder (`~/.local/state/kennel` on Linux), which an older kennel reads and writes too. Only one kennel runs at a time: opening the desktop app again brings its window to the front, or back if it was closed (on niri this needs `honor-xdg-activation-with-invalid-serial` in its `debug` section, the same goes for clicking a notification), and otherwise whichever starts second says kennel is already running and changes nothing. The window size and sidebar width live next to it in `desktop.json`.
