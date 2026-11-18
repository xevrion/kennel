# An account per workspace

Status: designed on 2026-11-18, revised the same day after review, and
built on branch `feature-workspace-accounts` the same day; unit tested, not
yet tried on a real screen. TODO.md tracks what is left under "Workspace
accounts on a real screen". This design also fixes "A tab loses its chat
when its folder's account changes under it": both ship together.

Where the build differs from the text below: `Place` is a struct (a folder
and the tab's workspace, so a folder that is gone counts as loose in the
tab's workspace) rather than an enum; the trial that works out who minds
(`Kennel::trial`, behind `account_shifts` and `keeps_for`) runs the real
change on the tabs, folders and workspaces and undoes it, so every path
compares the same way; `Confirm::DeleteWorkspace` carries its keeps; and
the switcher's row shows the account on its one line, after the counts.

Today a sidebar folder's environment can send claude or codex to a second
account (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, and an "Account name"). This
lets a workspace do the same, so a workspace works like a browser profile.
Switch to "Work" and every new tab there runs on the work account. The
picker and the library open on that account's sessions, the meter shows
that account, and the strip and the switcher say which account each
workspace is on. A folder inside that sets its own environment still wins.

The case it is for: one person with two Claude plans, a personal one and a
company one, who wants to see and resume old chats from both, side by side,
without logging out and in.

## Rules that never bend

- A claude or codex tab never resumes its session under an account that
  doesn't have it. Every way a tab's account can change asks first: the
  ones this design adds (a move to another workspace, a new workspace
  account, deleting a workspace) and the three that change it silently
  today (a folder's variables edited, a folder deleted, a folder moved
  inside a workspace; see "A folder changing under its tabs"). The last
  check at launch, which knows the account each tab last ran on, catches
  what gets through from those (an "anyway", a session opened where its
  account isn't, a hand edit): the tab fails with a message instead of
  starting an empty session. The one case it can't catch is a tab whose
  record an older kennel dropped, on an account nothing kennel knows points
  to any more (see "The last check, at launch"). (For codex the harm is smaller but real:
  `codex resume` on the wrong account fails rather than starting empty, so
  the check gives it kennel's clear message instead of codex's.)
- Every new field in tabs.json is optional with a default. A file without
  them loads unchanged. A file that sets no workspace account is written
  as before, but for the account each claude and codex tab last ran on,
  which main already writes and this writes for kennel's own account too
  ("The account a tab last ran on", below).
- A running tab stays on the account it started on until it starts again,
  as it does today for folders (`Tab::account`, `Started`), and everything
  that reads its sessions uses that account, not its place's current one
  ("Running tabs use the account they started on").
- Nothing about kennel's own account changes. With no workspace account
  set, every screen and every command behaves as it does today.
- kennel never writes to `~/.claude`, `~/.codex` or any account folder. An
  account is only the variables a tab starts with.

## Words

- **Account**: a claude config folder or a codex home, as today
  (`AccountLabel`). claude and codex each have their own; one name can
  stand for both.
- **Place**: where a tab sits, for its environment: in a folder, or loose
  in a workspace. A folder is always in exactly one workspace (its top
  folder's), so a folder alone names its place.
- **Workspace account**: the account the variables of a workspace give the
  tabs in it.

## Where it lives in tabs.json

`Space` gets the same two fields a `Folder` has, with the same meaning:

```json
"workspaces": [
  { "id": "0b7e…", "name": "Main" },
  { "id": "6f1d…", "name": "Work",
    "env": { "CLAUDE_CONFIG_DIR": "~/.claude-work" },
    "account": "work" }
]
```

| Field | Type | Default | Meaning |
|---|---|---|---|
| `env` | map of string to string | empty | Variables every tab in the workspace starts with, as typed. Skipped when empty. |
| `account` | string | none | The name the account goes by (typed in the dialog). None goes by the workspace's name. Skipped when none. |

```rust
// Space, in src/spaces.rs
#[serde(skip_serializing_if = "BTreeMap::is_empty")]
pub env: BTreeMap<String, String>,
#[serde(skip_serializing_if = "Option::is_none")]
pub account: Option<String>,
```

- `lenient_space` reads both leniently: `env` that isn't an object is
  empty, a value that isn't a string is left out, an empty `account` is
  none. A hand-edited relative `CLAUDE_CONFIG_DIR` is kept and treated as
  folders treat one today (one account per tab folder, `Roots::at`).
- `only_main` is false once Main has an `env` or an `account`, so a lone
  Main on another account is still written.
- `version` stays 1. No folder gains a field, and tabs use the one main
  already has, `account`, below.

### The account a tab last ran on

`TabSpec::account` (from main, `launch::moved_from`) is written by
`Kennel::launch` each time a claude or codex tab (not a custom agent)
starts, fresh or resumed: the account folder its agent keeps sessions in,
kennel's own included. A tab made from a session (opened from the picker,
forked, brought back after a restart) gets the session's own account folder
at once, before it ever starts, so one put where no workspace or folder has
that account still knows where its session is.

- It holds the account folder, not a name: names change, the folder is
  what claude and codex read.
- None means unknown: a tab from before the field, or one whose value was
  hand-edited into something that isn't a path (which loads as none, never
  costing the file).
- A kennel from before the field drops it when it saves
  (TabSpec keeps no unknown fields). The tab then reads as unknown, and
  the launch check falls back to looking under every account kennel
  knows. Today's `main` has the field and keeps it.

### An older kennel reading a newer file

There are two kinds of older kennel, and both lose the workspace account
for good the first time they save, not only until the newer kennel is back:

- One from before workspaces already forgets workspaces when it saves (see
  splits-and-workspaces.md), and the account with them.
- One with workspaces but without this (today's `main`) keeps the
  workspaces but drops `env` and `account` from each: `lenient_space`
  (src/spaces.rs) reads only `id`, `name`, `columns` and `focus`, and the
  next save writes only those.

Either way it runs a workspace's loose tabs on kennel's own account from
then on, and the newer kennel, started again, finds no account on the
workspace either; it has to be set again by hand.

What that costs, plainly: a claude or codex tab of the Work workspace that
sits in no folder, with a session, would not find it under `~/.claude`.
Today's `main` keeps the tab's `account`, which this kennel writes at every
launch and on every open, and `launch::moved_from` checks it first, so it
fails the tab with "This session is in ~/.claude-work, and no folder points
there now. Set a folder's CLAUDE_CONFIG_DIR to it and move the tab there,
or start a new session." Setting the account on a folder there, or on the
workspace again back in this kennel, resumes it; nothing is lost. A test
in app/accounts_tests.rs saves such a file, strips `env` and `account`
from its workspaces as `main` does, and checks that.

Only a kennel from before the record (a build from before tabs kept their
account, with or without workspaces) starts `claude --session-id` there,
an empty session with the same id. The work transcript is untouched, and the tab keeps its
session id in tabs.json, so once the account is set again it resumes as
before, provided nothing was done in the empty session. But the session id
is kept only that long: while the tab runs on the wrong account kennel
follows its session as it changes (`Kennel::learn`), so a `/clear` there
replaces the work session's id in tabs.json, and the transcript has to be
found in the library under the work account.

The changelog says this in the same line as the workspace account: an
older kennel forgets a workspace's account, shows its tabs as on another
account until a folder points there, and only one from before the record
starts an empty session.

Tabs in a folder that sets its own account are not affected at all: the
folder's `env` is a field every older kennel knows.

## How the environment layers

A tab starts with, each on top of the one before:

1. kennel's own environment (with the variables `launch.rs` strips);
2. its workspace's `env`;
3. its folder's chain, outermost first;
4. what kennel adds for the tab itself (`KENNEL_*`, the status line
   bridge's `--settings`).

There is no per-tab environment ("Pick the account per tab" in TODO.md is
separate). A pinned tab keeps its folder, so it keeps that folder's place.

In code, the place a tab's environment comes from becomes a type, in
src/folders.rs next to `Group`:

```rust
// Where a tab's variables come from: a folder (which is in one
// workspace), or loose in a workspace (None for the first).
pub enum Place<'a> {
    In(&'a str),
    Loose(Option<&'a str>),
}
impl Place<'_> { pub fn of(spec: &TabSpec) -> Place<'_> }
```

- `folders::env_of(folders, folder, home)` is gone, replaced by
  `env_at(folders, spaces, place, home)`: the workspace's variables (the
  folder's workspace for `In`), then the folder chain. A folder that is
  gone counts as loose in the tab's workspace.
- `Kennel::vars`, `Kennel::roots`, `account_label`, `account_moves` and
  `AccountLabels::dir` take a `Place` instead of `Option<&str>`. Every
  caller that passes `tab.spec.folder` today passes `Place::of(&tab.spec)`.
  The compiler finds every one.
- `folders::accounts(folders, tabs, home)` becomes
  `accounts(folders, spaces, tabs, home)` and adds each workspace's account
  after kennel's own and before the folders', each once.

## Naming

`AccountLabels::new(folders, spaces, home)` works out names as today, with
workspaces as setters too. `Kennel::labels` caches them; the cache is keyed
on the folders and on each workspace's `id`, `env` and `account` (not only
the folders, as today), so a workspace changing account renames rows at
once. A test sets a workspace's account with the folders unchanged and
checks a loose tab's label changes.

1. a name typed on any workspace or folder that sends the agent there
   (workspaces first, in switcher order, then folders, in sidebar order);
2. else the name of the first workspace that sends it there;
3. else the name of the first folder that does;
4. else "default" for kennel's own, or the account folder's name.

Then `unique` as today, so two accounts never read alike. Picking an
account that already has a name for a workspace (below) writes that name
as the workspace's `account`, so giving a second workspace the work account
never renames it to that workspace's name.

## Setting it

From the switcher: a person button on each row, beside rename and delete,
and `a` on the highlighted row, shown in the switcher's hint line with `r`
and `delete`. Like `n`, `r` and `delete`, `a` is a key of the switcher's own
context in actions.rs, not a keys.rs entry: it means nothing anywhere else.
The tab menu's "Move to workspace" submenu is not the place for it.

It opens "Account for Work", a short list like the switcher:

- "default", with where it keeps sessions (`~/.claude`, `~/.codex`);
- every other account kennel knows (`Kennel::accounts`, by name, with its
  folders), the one the workspace is on now marked;
- "Another account…", last, which opens the folder environment dialog
  worded for the workspace ("Work's environment", "Tabs in this workspace
  start with these"), the same `KEY=VALUE` text, the same "Account name"
  field and the same checks (`parse_env`, and the name needs
  `CLAUDE_CONFIG_DIR` or `CODEX_HOME`). With no variables yet the text
  starts with `CLAUDE_CONFIG_DIR=~/.claude-` and the cursor at its end.

`enter` or a click picks a row; `esc` closes. Picking an account writes
only its account variables into the workspace's `env` (with `~` for the
home folder), keeps every other variable typed there, and sets `account` to
the account's name. "default" removes the two account variables and the
name. A workspace's other variables (a `PATH`, an API base) are only
changed in the dialog.

### A folder back on kennel's own account

Inside a workspace on work, a folder may want kennel's own account. The
same list opens for a folder, from "Account…" in the folder menu (above
"Environment…"), titled "Account for api". There "default" can't just
remove the folder's variable, since the workspace's would show through, and
it never writes `~/.claude` as a path (claude reads its login from
`CLAUDE_CONFIG_DIR` when set, so that would be a different login state):

- With the workspace setting no account variable, "default" removes the
  folder's account variables, as for a workspace.
- Otherwise it writes the variable empty, `CLAUDE_CONFIG_DIR=`, which
  `parse_env` already accepts and `Roots` reads as unset. A tab never sees
  the empty value: `Launch::command` removes an empty `CLAUDE_CONFIG_DIR`
  or `CODEX_HOME` from its environment (`launch::unset_when_empty`), and
  "Copy resume command" says `env -u CLAUDE_CONFIG_DIR`. That is what makes
  it unset for claude, whose own code (read from the 2.1.311 binary, not
  run) takes the variable with `??`, so an empty one is a path relative to
  the tab's folder, while its login check reads empty as unset. When
  kennel itself was started with `CLAUDE_CONFIG_DIR` set, kennel's own
  account is that folder, so it writes that path instead.
- The folder's environment dialog shows the empty line as typed, and its
  hint says "an empty CLAUDE_CONFIG_DIR= starts them with it unset, on the
  default account".
- An older kennel reads the empty value as unset too, but passes it to the
  tab as it is, so a claude tab in such a folder may not run on kennel's
  own account there.

Picking from this list goes through the same question as editing the
variables by hand ("A folder changing under its tabs").

Changing the account then goes through the check below before it is saved,
and the toast says what happened: "Work runs new tabs on work".

## A tab whose account would change

`account_change` (app.rs) already says whether a claude or codex tab with a
session would look for it under another account. Everything below is built
on it, now fed a `Place`.

Three things can change a tab's account, beyond the folder moves that ask
today:

1. **The workspace's account changes.** Tabs in it with a session, loose or
   in a folder that doesn't set that variable itself.
2. **A tab moves to a workspace on another account**, alone (tab menu,
   drag onto the strip, the switcher's move).
3. **A folder moves to a workspace on another account**, when its own
   variables don't set the one that differs.

Also: **deleting a workspace** moves its tabs and folders to another, so it
is case 2 and 3 at once.

In each case kennel keeps the tab on the account its session is on, the
same way every time (`Kennel::keep_accounts`):

- A **top folder** holding such tabs gets the old account's variables
  written into its own `env` (only the account variables that differ, `~`
  for home). Its tabs stay where they are. When that would move another
  tab in it off its account (one running on the new account already, or
  kept on a third), the next folder in, toward the tab, gets it instead;
  with no folder that works, the tab goes as a loose one does below
  (`Kennel::keep_by_folder`, each keep tried on the changed state).
- **Loose tabs** go into a folder on the old account at the top of the
  destination: one already there that gives exactly that account, else a
  new folder named after the account ("default", "work") with those
  variables. A name already taken by a folder there takes a number, as
  account names do.

Tabs with no session (a shell, a custom agent, a new claude that never
ran) follow the workspace: they have nothing to lose.

This is always asked first, with the existing confirm dialog
(`Confirm::MoveFolderInstead` grows into one that also carries the keeps;
`Instead` gains `keep: Vec<Keep>`). Nothing moves, no folder is made and no
account is saved until you say yes. The words, for the usual cases:

- Account change: "Change Work's account?" / "3 tabs have their sessions
  on the default account, and on work they would not find them. kennel keeps them
  on default: 2 in a folder called default, and the folder api keeps
  default too. New tabs in Work run on work. No tab closes." / "Keep it" /
  "Change account". "Keep it" brings the environment dialog back as typed
  when the change came from there, as for a folder.
- One tab moved: "Move “fix login” with its account?" / "Its session is on
  the work account, and Personal runs tabs on default, where it would not
  find it. kennel puts it in a folder called work in Personal, which keeps
  it on work. No tab closes." / "Move".
- A folder moved: the same, with "the folder api keeps work".
- Delete: the delete question adds "They keep the work account in a folder
  called work." and still asks once.

When a tab's account comes from its folder and the move would also leave
that folder, the existing "Move folder" answer comes first; whatever still
changes after it is kept as above, in the same question.

A running tab gets the same treatment, since it would change account the
next time it starts. For a running tab the account compared is the one it
started on (`Started`), and a running codex tab whose session id kennel
hasn't learned yet counts as having a session: it has one, under the
account it started on. The keep never stops, sleeps or restarts a tab.

## A folder changing under its tabs

Today three things change a claude or codex tab's account without a word,
for sleeping and running tabs alike (a running one at its next start), so
a claude tab starts an empty session with its id, and a `/clear` there
then replaces the real session's id in tabs.json (`Kennel::learn`); a
codex tab fails to resume:

1. editing a folder's variables (`submit_env` saves through
   `set_folder_env`);
2. deleting a folder (`delete_folder_here`): its tabs, pinned ones too, go
   to its parent or the top level, and the folders inside it are re-parented
   the same way, so their tabs lose its variables too;
3. moving a folder inside its workspace (`place_folder`: "Take out", up and
   down in the folder menu, dragging a folder onto or into another), when
   that takes it out of or into a folder that sets the variable.

Each now asks first, the way a tab dragged out of its folder's account does
(`place_leaves_account`, `Confirm::LeaveAccount`): one question, nothing
changes until you answer, "Keep it" leaves everything as it was.

- **Who minds.** One helper, `Kennel::account_shifts(after_folders,
  after_spaces) -> Vec<(u64, &'static str)>`, works out the change on a copy
  (as `would_place_folder` does) and returns every tab whose account would
  differ, with the variable: each claude or codex tab with a session (or
  running, as above), comparing the account it runs on now (`Started` when
  awake, else its place's) with its place's account in the copy. All three
  paths, the workspace account change and the workspace moves use it, so
  they can't disagree; `account_moves` becomes a call to it.
- **The question.** `Confirm::LeaveAccount` grows a `change` saying what
  waits on the answer: `Tabs { tabs, group, before }` as today,
  `FolderEnv { id, env, account }`, `DeleteFolder(id)` and
  `PlaceFolder { id, at }`. The words name the folder and the account:
  - edit: "Change api's account?" / "2 tabs in it have sessions on the work
    account. With these variables they would look for them on default and
    not find them, so kennel won't start them until they are back on work.
    The sessions stay on disk." / "Keep it" / "Change anyway". "Keep it"
    leaves the environment dialog open with what you typed.
  - delete: "Delete api?" / "2 tabs in it and in the folders inside it
    have sessions on the work account, which api gives them. …" / "Keep it"
    / "Delete anyway". Deleting a folder still asks nothing when no tab
    minds, as today.
  - move: "Move api out of its account?" / the same body / "Keep it" /
    "Move anyway". A drag that would ask draws its drop line as usual and
    asks on drop.
- **"Anyway" is safe.** The tabs move to the new account in tabs.json, and
  each still remembers the account it last ran on (`account`), so the
  launch check below fails it with a message instead of starting it empty.
  Moving it back, or setting the variable again, lets it start. A running
  tab keeps running on its old account until it stops. The question names
  only the tabs whose account changes, though every tab picked moves.
- **A tab counts as on the account its session is on.** The trial, the
  keeps and `shift` read it from `Kennel::session_dir`: the account it
  started on while it runs, else where its saved session is
  (`launch::moved_from`), never just where it sits. A tab already off its
  account is not asked about and not kept there; a change that brings it
  back simply lets it start.

`keep_accounts` (moving such tabs into a folder on their old account) is
not offered here: in the sidebar you are looking at the tabs, and the
question plus the check is what a tab drag does today. Workspace changes,
where the tabs are out of sight, keep them as above.

### The last check, at launch

`Kennel::launch` checks claude and codex tabs with a session that aren't
started fresh (`Kennel::moved`, `launch::moved_from`). Let `now` be the
account the tab's place gives it:

1. The tab last ran on `now`: start as today.
2. Else, the transcript is under `now` (someone copied it there, or the tab
   never recorded its account and sits where its session is): start, and
   `account` becomes `now`.
3. Else, the transcript is under the account it last ran on, or under any
   other account kennel knows (every workspace's and folder's, and those
   running tabs started on): the tab fails instead of starting, with
   "This session is in ~/.claude-work. Move the tab back to Work, or start
   a new session." and a "Move back" button, which takes it to the first
   place on that account: loose in its own workspace, its folders, then
   the other workspaces the same way. With no such place it says "no
   workspace or folder points there now" and which variable to set, as
   `CLAUDE_CONFIG_DIR=` with nothing after it for the default account
   (`account_value`), never `~/.claude` written out. A fork that hasn't
   written its own transcript yet goes by the session it copies.
4. Else (no transcript anywhere, as for a new claude tab that never got
   one): start as today, and `account` becomes `now`.

It catches the folder and workspace changes answered "anyway", a tab
opened somewhere its session's account isn't, and a hand-edited file. It
can't catch everything: a tab whose record was dropped by an older kennel,
on an account nothing kennel knows points to any more, is looked for only
under the accounts kennel knows, and so still starts an empty session
under its id there, as the section on older kennels says.

### Running tabs use the account they started on

`Started` keeps the whole `Roots` the tab started with (and the name), not
only its own agent's folder. `Kennel::tab_roots(tab)` is that for an awake
tab and its place's `roots` for a sleeping one, and every reader of an
existing tab's sessions goes through it instead of
`roots(tab.spec.folder)`: the codex discovery and `look_again` (a codex tab
whose id isn't learned yet looks only under the account it started on),
`Kennel::learn` following a `/clear`, the brake (`ui/brake.rs`
`account_of`), the meter and usage, `answer.rs`, `turns.rs`, `tripwire.rs`,
`quicklook.rs`, `receipt(s).rs`, `elsewhere.rs` and the close question's
"unsaved" check. `roots(place)` stays for "where would a tab here run": new
tabs, the new tab dialog's line, moves and the checks above. The compiler
lists every caller once `roots` takes a `Place`.

## Following the workspace

### New tabs

A new tab goes where it goes today (the workspace on screen, its folder if
any) and takes its place's account. The new tab dialog's line follows the
place: "claude will run on the work account, in ~/.claude-work". The line
shows once there is more than one account, as today.

### The picker and the library

When the workspace on screen sets an account, the picker (`alt+g`) and the
library open with `acct:work ` already typed, so its sessions show first,
and the chip under the field says so. The chip's x drops the whole word and
shows every account's sessions, as for any chip (`drop_chip`). backspace
stays ordinary text editing: no key gets a special case for one word, and
the field doesn't change under you. The chip's tooltip says "From the
workspace. Click to see every account". Only an empty open gets it: the
library opened from the picker takes the picker's query along, a library
opened on a session it should select types nothing, and the usage view
(which compares accounts) types nothing. Nothing is remembered: each open
starts from the workspace again.

`acct:` takes the workspace account's name, from `account_names`, which
adds each workspace that sets an account (its label, and its own name when
they differ), the way it adds folders today. A workspace that sets only
`CLAUDE_CONFIG_DIR` matches claude sessions only: its codex tabs are on
kennel's own account, so `acct:work` is right to leave them out.

`tab` inside the picker searches what the filter words allow, so it
searches the work account first too. Every account kennel knows is listed
and searched: kennel's own, each workspace's and each folder's.

### Opening a session where its account is

`folder_for(session, wanted)` becomes `place_for(session, wanted)` and
returns a `Place`. It tries, and takes the first whose account has the
session:

1. `wanted` (the workspace on screen, or the folder asked for);
2. loose in the workspace on screen;
3. each folder of the workspace on screen, in sidebar order;
4. each other workspace in switcher order: loose there, then its folders.

So a session stays on screen when it can, and otherwise opens in the
workspace that carries its account and brings it on screen, as a folder in
another workspace does today. The picker, the library, `why --open`,
`kennel-desktop open SESSION`, forks, sessions picked up after a restart and
"Recently closed" all go through it. A reopened tab goes back to its
workspace when that workspace's account has its session, else where
`place_for` puts it.

### The meter and usage

The meter already shows the open tab's account; with `account_of` taking
the tab's place, a loose tab in Work shows the work account. With no tab
open it shows the workspace's claude account, not always the default one.
The usage popover and the usage view already show a block per account they
know; they learn workspace accounts through `Kennel::accounts`.

### Continue in…

`hand_off_targets` adds one target per workspace that sets an account, in
switcher order, before the folders' ("Continue in claude on work"). The
handoff `Account` gets a `Place` instead of a folder id. A workspace target
opens the tab loose in that workspace and brings it on screen. Targets stay
one per account folder, so a workspace and a folder on the same account
show once (the workspace's, as it comes first).

### The doorbell and the command line

- `open --task` with no `--folder` opens in the workspace on screen, with
  its account, and the question it asks (ui/callers.rs, `opens_in`) names
  that workspace and its account when it isn't kennel's own, as it names a
  folder's.
- `--folder NAME` finds the folder in any workspace, as today. A folder it
  makes is made in the workspace on screen, under its account.
- `open SESSION` and `why --open` go through `place_for`. A tab's request
  for a session is let through when its account is kennel's own, any
  workspace's or any folder's (`account_known`), the places `place_for`
  can open it in.
- No new flag. `--workspace NAME` would be the next one if people ask.

### why, log, usage, commits

`why::accounts` reads tabs.json and calls `folders::accounts` with the
workspaces, so `why`, `log`, `usage`, `commits` and recover read every
workspace's account as they read every folder's. Still read only: tabs.json
is never written by them.

### What shows which account a workspace is on

- The switcher's row says it on its second line, after the counts and a
  person mark: "3 awake · work". kennel's own says nothing, as a tab's row
  says nothing for it.
- The person mark is the icon kennel already bundles, `assets::USER`
  (`user-round.svg`, used by the new tab dialog's account line), drawn at
  the strip's and the row's existing icon size in the text color the label
  beside it has (`Tokens`), so it needs no new asset or control. The
  switcher's account button is the same icon in the shared icon button
  `controls.rs` gives rename and delete.
- The strip: each segment of a workspace on another account starts with the
  same person mark, and hovering says "Work, on the work account
  (~/.claude-work)". `strip_fits` counts the mark, so a strip that no longer
  fits shows the switcher's chevron as today.
- "Move to workspace" in the tab menu names the account after each
  workspace that has one.
- Rows, the pane header's badge and the window title are unchanged: they
  already name the tab's account, and the tab's account is what matters.

### Saved sets

A set keeps "the folder's environment, so a second account comes along"
(src/sets.rs). With workspaces carrying an account:

- **Saving** keeps the environment the folder's tabs start with: the
  workspace's variables, then the folder chain's, as typed (`folder_env`
  takes the workspace's `env` first; `save_set` passes the real
  `workspaces`, not an empty list). So a set saved in Work opens on work
  anywhere, and one saved from a folder set back to default keeps its empty
  `CLAUDE_CONFIG_DIR=` and opens on default anywhere.
- **Opening** puts the set's environment on the new folder, as today, so it
  wins over the workspace it opens in. A set that carries no account
  variable follows that workspace's account, like any new tab.
- No session is at stake (a set's tabs always start new), so neither asks.
  The save dialog says it: "…with their names, notes and brakes and the
  environment they start with, on the work account." The new tab dialog's
  account line, with a set picked, names the account the set opens on.
- sets.json gains nothing; a set saved before this keeps its folder-only
  environment and works as before.

## Settings and keys

Settings gains nothing. The account is a workspace's, set from the
switcher, or a folder's, from its menu. The only new key is `a` in the
switcher, above.

## What this leaves alone

- A folder's environment dialog works as today, apart from the question
  when a tab minds and the hint about an empty account variable.
- Workspaces with no account look and behave exactly as today.
- A per-tab account ("Pick the account per tab") and a `--workspace` flag.

## Docs

- desktop/README.md: "Workspaces" says a workspace can carry an account and
  what follows it; "Accounts per folder" becomes "Accounts per workspace and
  folder" (keeping the old heading's anchor working with a short line), and
  says the order: workspace, then folder. The filter words table's `acct:`
  row names workspaces. The new tab dialog, picker and meter lines follow.
- help.rs: `a` in the switcher's keys.
- CHANGELOG.md, under 0.1.0's Added, beside the workspaces line: a workspace
  can carry an account, and an older kennel runs a workspace's loose tabs on
  kennel's own account (no session is lost).
- CHANGELOG.md, under 0.1.0's Fixed: editing, deleting or moving a folder
  asks first when a tab in it would change account, and a claude or codex
  tab whose session is on another account waits with a message instead of
  starting empty.
- PRIVACY.md: tabs.json keeps each workspace's environment and account
  name, and the account folder each claude or codex tab last ran on when it
  isn't kennel's own; why, log and usage read the accounts workspaces point
  to.
- TODO.md: both entries ("An account per workspace", "A tab loses its chat
  when its folder's account changes under it") are ticked with what was
  tested. The `--workspace` flag stays listed, if people ask.

## Tests

In src/folders.rs and src/spaces.rs:

- a workspace's variables reach its loose tabs and the tabs of its folders;
- a folder's variables win over its workspace's;
- a tabs.json without `env` or `account` on its workspaces loads and saves
  byte for byte as before;
- a lone Main with an account is written, and read back the same;
- a hand-edited `env` that isn't an object, or values that aren't strings,
  load as nothing, and the file still loads;
- accounts lists each workspace's account once, kennel's own first;
- an account is named by a typed name, then the workspace, then the
  folder, and two never read alike;
- picking an account that a folder named keeps its name.

In desktop/src/app.rs, against a throwaway state folder and a fake home:

- a new tab in a workspace on work says and starts with
  `CLAUDE_CONFIG_DIR` of work; one in a folder that sets its own says that;
- changing a workspace's account asks, and keeps every claude and codex
  tab with a session on its old account (loose ones in a folder, folders
  by their variables), and moves none without a session;
- cancelling leaves the workspace, its folders and its tabs as they were;
- a tab moved alone to a workspace on another account asks and lands in a
  folder on its own account there, reusing one that is there already;
- a folder moved to a workspace on another account keeps its tabs' account;
- the existing "Move folder" question and the keep come in one question;
- deleting a workspace on an account keeps its tabs on it;
- a running tab says the account it started on throughout;
- `place_for` opens a work session in Work from Main, and stays on screen
  when the workspace on screen fits;
- the launch check fails a tab whose session is under the account it last
  ran on even when nothing points there any more, falls back to every known
  account for a tab with no record, starts one whose transcript is under
  its new account, and starts a new tab's session as before; a failed start
  leaves `account` as it was;
- `account` is written for every claude and codex tab that starts, never
  for a shell or a custom agent, and saved; a tab opened, forked or brought
  back from a session where no place has its account fails instead of
  starting empty;
- the failed tab's advice, followed from the workspace's account list,
  asks nothing and lets it start; a tab already off its account is never
  asked about;
- "Move to new folder" and a drag name only the tabs whose account changes;
- editing a folder's account variable, deleting a folder (with a folder
  inside it holding a tab on its account) and moving a folder out of one
  that sets the variable each ask when a claude or codex tab with a session
  minds, asleep or running, and ask nothing when none does; "Keep it"
  changes nothing; "anyway" changes it and the tab then fails at launch;
- a running tab, and a running codex tab with no id yet, read sessions,
  brake and meter from the account it started on after its folder's
  account changes;
- "default" for a folder in a workspace on work writes an empty
  `CLAUDE_CONFIG_DIR=`, which runs it on kennel's own account; for a folder
  in a workspace on default it removes the variable;
- a set saved in a workspace on work keeps work's variables and opens on
  work in Main; a set with no account variable opens on the workspace's;
- the label cache changes when only a workspace's account changes;
- the picker's chip drops the prefilled `acct:` word whole;
- the picker and the library open with `acct:` typed only in a workspace on
  an account, and only when opened empty;
- the meter's account follows the workspace with no tab open;
- hand-off lists a workspace's account once, before the folders';
- `why::accounts` reads a workspace's account from tabs.json.

KENNEL_DEMO steps for screenshots: `space-account` (opens the list for the
workspace on screen), `space-account-pick=NAME` and `space-account-env`.
Checked on a real screen before it counts as done: the switcher's row and
strip mark, the list, the question, and the picker's chip, in a dark and a
light theme.
