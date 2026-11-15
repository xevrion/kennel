# Agents that survive kennel

Status: a design and a spike, not a feature. The spike is behind the `holder`
cargo feature, off by default, and nothing in the app uses it yet. The
default build is unchanged.

## The problem

Today every tab's terminal belongs to the kennel process. Closing the window
already leaves agents running (the doorbell and the tray keep kennel alive),
but three things still end every agent at once:

- kennel crashes,
- you install a new kennel and restart it,
- you quit kennel on purpose while an agent is in the middle of a turn.

kennel recovers from all three by resuming each tab by its session id, and
`mid-turn.json` says which turns were cut off. That keeps the transcript, but
the turn itself is lost: the agent stops halfway through an edit, a test run
or a long plan, and you have to ask again. Terminal multiplexers that run a
background server do better here, because the agents never belonged to the
window in the first place.

## The idea

A small process per kennel, the **holder**, owns the tabs' terminals. The app
asks the holder to start a tab's program, and attaches to it to draw it and
type into it. When the app goes away, for any reason, the holder and the
agents keep going. The next kennel attaches again and gets what the agents
wrote while it was gone.

```
kennel-desktop (the app)          kennel-desktop holder serve
  terminal view, sidebar   <--->    terminal per tab, ring of output per tab
  undo, brake, status          |        |
                               |        +-- claude --resume ...
             local socket or   |        +-- codex resume ...
             named pipe, same  |        +-- your shell
             user only --------+
```

The holder holds terminals and nothing else. Everything people see stays in
the app: the sidebar, status, undo, who wrote this, the brake, settings.

## What the spike does

`kennel-desktop holder` (desktop/src/holder/) with the feature on:

- `holder serve` is the holder. It takes a lock in `STATE/holder/`, so only
  one runs per kennel, and listens on the doorbell's transport
  (platform::ipc) at its own address in that folder.
- A client starts it with `platform::process::spawn_detached`: on Linux and
  macOS a new session and a second fork, so neither kennel's process group,
  its terminal's hangup nor kennel's death reaches it, and init or launchd
  reaps it; on Windows no console, a new process group and breakaway from
  kennel's job (written, not built or tried).
- Each tab's program runs in a terminal the holder opened, through the same
  `pty::Pty` the app uses, so a held tab starts exactly as a tab does now.
- The holder keeps the last 2 MiB of each tab's output in a ring, counted in
  bytes from the program's start. A client attaches with "I have seen N
  bytes"; the holder sends everything after N that it still has, then live
  output, all under one lock, so nothing is lost or sent twice between the
  replay and what follows.
- One client per tab. A second attach takes the tab, and the first is told
  it is gone. A client that falls 256 frames behind is let go and can
  attach again from where it got to, so a stuck app never holds an agent up
  or grows the holder's memory.
- An attached client sends input and resizes on the same connection.
- The holder leaves when nothing runs, nobody is attached and every ending
  has been heard by a client. A program that ended while no client was
  attached keeps its last output and exit code until one attaches.
- `holder quit` ends every held program and the holder.
- Nothing runs on a timer. Every thread waits on a socket, a terminal or a
  channel.
- The wire format is frames: a kind byte, a four-byte length, the bytes,
  with JSON for requests that have fields. The listing carries a protocol
  number and the holder's version, for upgrades.

`spawn`, `list`, `attach`, `kill` and `quit` are also command line forms, so
each client in the tests is a separate process that really ends.

### Tested

On macOS 27 (Apple silicon), with stand-in agents that are shell scripts:

- An agent keeps running after the client that started it exits; a new
  client process attaches and gets exactly the bytes written while no client
  ran, none from before (tests/holder.rs and holder/serve.rs).
- A client killed with SIGKILL while attached leaves the agent running and
  the tab free for the next client.
- An agent that ends while nobody watches: the next client gets its last
  output and its exit code, then the holder leaves.
- A second client takes a tab, the first hears it is gone, and the first
  one's typing no longer reaches the agent.
- A resize reaches the agent (`stty size` inside it).
- A second holder for the same kennel finds the lock and ends; quitting the
  holder ends its agents.
- The ring keeps the same last bytes however the output was split, and says
  when it let older bytes go. Broken frames are errors, never a wait.

Measured once, by hand: an idle holder with one agent used 0.01 s of CPU at
start and none over the next 10 s; it took 18 MB resident (a debug build).

## Replaying the screen

The app keeps an alacritty grid per tab. After a crash or a restart that grid
is gone, so the new app needs the screen as it is now, not just the bytes it
missed. Three ways:

| | Ring of bytes (the spike) | Grid in the holder | Ring, modes and a redraw (proposed) |
|---|---|---|---|
| what the holder keeps | the last 2 MiB of output | an alacritty grid with scrollback per tab | the ring, plus a few terminal modes |
| reconnect, app still has its screen | exact: the bytes after N | exact | exact |
| fresh app | right once the ring reaches back past the last full redraw; modes set before it are lost | exact, scrollback included | right: modes first, then the ring, then the agent redraws |
| holder's size and CPU | small, no parsing | a second terminal engine per tab, parsing every byte twice while attached | a byte scanner for a handful of sequences |
| upgrades | the ring has no format | the grid's serialized form is a contract between versions | the modes are a short list |

The proposal: keep the holder dumb. It tracks only the modes a screen can't
be drawn right without (alternate screen, bracketed paste, mouse reporting,
the kitty keyboard flags, cursor visibility and style) and sends them before
the replay. After attaching, the app resizes the terminal one row smaller
and back, so full-screen agents like claude and codex, which redraw on a
resize, draw their whole screen again. The scrollback a fresh app gets is
what the ring kept; a line in the tab ("kennel restarted here") marks where
the old screen ended.

## Security

- The holder answers only its own user. On Linux the socket sits in
  `STATE/holder/`, mode 0700, so nobody else can reach it. On macOS the same,
  or in the per-user temporary folder when the state folder's path is too
  long for a socket, as the doorbell does. That folder is the one macOS
  names through `confstr`, never a `$TMPDIR` from the environment, which
  could name `/tmp`. The holder won't listen in a folder that isn't yours
  or that others can open. That closes the socket to others, but it does
  not stop someone who can write to the state folder from moving
  `holder/` aside and listening in a folder of their own at the same
  address. On Windows the named pipe carries the doorbell's ACL: this
  user, this machine.
- As a second lock, the holder asks the socket who called (`SO_PEERCRED`,
  `getpeereid`) and refuses anyone else before reading their request. On
  Windows it doesn't check the pipe client's token yet and rests on the
  pipe's ACL alone.
- The app checks the other way too: before it sends anything it asks the
  socket which user the holder runs as, the same way, and tells anyone
  else nothing, so a swapped folder never gets a tab's program,
  environment or keys. On Windows the app already turns away a pipe
  another user made.
- Anything running as you can attach and type into your agents. That is no
  more than it can do already (attach a debugger to them, write to their
  folders), and it is why the holder listens on nothing but a local socket.
- The ring lives in memory only. It is never written to disk, since output
  holds secrets as often as code. PRIVACY.md would say this.
- The holder opens no network connection and installs nothing into the
  agents, the same as the app.

## macOS permissions

macOS asks for permission (microphone, camera, Documents and Desktop,
screen recording, automation) on behalf of the "responsible" app of a
process, which children inherit through fork and exec. A new session
(setsid) does not change it. So:

- A holder started by kennel.app is kennel's, and every agent it starts is
  too, exactly as today: an agent asking for the microphone or your
  Documents folder asks as kennel, and what you allowed kennel stays allowed.
- That holds after kennel.app quits or crashes: the holder's responsible app
  is still kennel's bundle.
- It is why the holder must be started by the app, not registered as a
  launchd agent. A launch agent would be responsible for itself, so its
  agents would ask as a bare binary, or silently be refused.
- Keychain items (claude keeps its login there) check the program asking,
  claude or node, not kennel, so nothing changes. They need your login
  session, which the holder keeps until you log out.
- A new kennel.app with a different signature can lose the grants made to
  the old one. That is already true today for kennel itself, and the holder
  doesn't change it.
- The holder is not an app, so App Nap doesn't slow it. The power assertion
  that keeps the Mac awake while agents work lives in the app today; while
  no app is attached, the holder should hold it.

None of this is tried yet: it is what Apple documents and what the code
does. Before it ships, someone tries on a Mac with kennel.app: a tab asking
for the microphone from a held tab, the app quit with alt+q and crashed with
`kill -9`, and launchd's handling of kennel.app's processes when the app
ends.

## Windows

- ConPTY's pseudoconsole belongs to the process that created it, so the
  holder creates it (portable-pty does, inside `Pty::spawn`) and owns the
  OpenConsole process behind it, which kennel ships beside the exe. The job
  object that ends a tab with its tree (`process::hold_tree`) is the
  holder's too.
- The holder is started detached, in a new process group, and out of
  kennel's job, so a terminal's or an IDE's job that ends with kennel does
  not take it along. A job that allows no breakaway keeps the holder inside
  it; then the holder dies with that job, and kennel should say so.
- A running exe can't be replaced, so a held kennel-desktop.exe would block
  the next install. The holder should run from a copy with its version in
  the name, in the state folder, or be its own small exe.
- Not built or run on Windows yet.

## Upgrades

- The listing carries `protocol` and `version`. A new app attaches to a
  holder whose protocol it speaks; an app keeps speaking the protocol before
  its own for one minor version.
- A holder it can't speak to keeps running its agents. The app says "3
  agents are still running in the older kennel" and offers to restart them
  now (stop and resume by session id, as today) or let them finish. New tabs
  go to a new holder at its own address meanwhile.
- The holder is the same binary as the app in the spike. Shipped, it should
  be a small program of its own (no GPUI, a few MB) that rarely changes, so
  most upgrades leave it alone. Handing the terminals to a new holder in
  place (passing the terminals' file descriptors across an exec) is possible
  on Linux and macOS, and not planned.

## Reboots and logouts

The holder ends with your session, and the agents with it. The next kennel
finds no holder and does exactly what it does today: every tab resumes by
its session id, and `mid-turn.json` says which turns were cut off. The
holder never makes a reboot worse than now.

## Failure modes

| what happens | what the user gets |
|---|---|
| the app crashes or is killed | agents keep running; the next start attaches and redraws each tab |
| the holder crashes | its terminals close and the agents end, as an app crash does today; the app sees the connection end, and each tab goes to sleep and resumes by id |
| the holder hangs | requests time out after 5 seconds; the app says so and offers to stop it (its pid is in the listing and the lock) |
| an older or newer holder | see "Upgrades" |
| two kennels with their own state folders | two holders, one each |
| the app reads too slowly | let go and attaches again from where it got to |
| the ring let output go | the attach says `missed`; the app marks the gap and the redraw fixes the screen |
| a socket left by a crash | the lock decides who listens; the holder clears it |
| a holder started and never given a tab | it waits, using no CPU, until a tab or a quit; the app starts one only to start a tab |
| out of terminals or memory | spawn is refused with the reason, and the tab shows it as a start error does now |

While no app runs, undo takes no copies, the brake doesn't watch usage and
no notifications show. The holder holds terminals only; when an app attaches
again it takes a copy for undo at once and reads usage again.

## How it would fit into the app

- `holder::client::Held` gives the same events as `pty::Pty`, so the terminal
  view takes either. A tab's holder id is its kennel tab id.
- At start, the app lists the holder's tabs. A tab in `tabs.json` that is
  held and running is attached, not resumed. A held tab missing from
  `tabs.json` (a lost file) comes back as a tab. A tab that isn't held starts
  as now.
- Spawn sends the tab's whole environment, so a holder started by an older
  app still starts tabs with the new app's.
- Sleep and close stop the held program, as they stop a tab's program now.
- Quit asks whether to leave agents running or stop them, a setting with the
  owner's choice of default. A crash or an upgrade always leaves them.

## Why this isn't tmux

kennel is not a terminal multiplexer (TODO.md, "What kennel is not"), and the
holder doesn't make it one:

- No splits, panes or windows: the holder has a list of terminals, and only
  the app shows them, one tab at a time.
- No remote attach: a local socket for your user only, no network, no ssh
  mode, no sharing a session.
- No config language, key table or prefix key: the holder takes six requests
  and has no settings.
- No UI of its own: no status bar, no copy mode, nothing to learn. If kennel
  is not running, there is nothing to attach with but kennel.

It is the part of a terminal app that outlives its window, nothing more.

## What's left

| work | size |
|---|---|
| the terminal view on `Held`, behind the feature; attach at start | M |
| the mode tracker and the redraw after attaching | S |
| the caller's user id checked on every connection | S |
| quit's question and its setting; the power assertion in the holder | S |
| the holder as a small program of its own, versioned for upgrades | M |
| Windows: build, ConPTY, job breakaway, the locked exe | M |
| the test bar: crash, quit and upgrade with real agents on all three systems, by a tester | M |
