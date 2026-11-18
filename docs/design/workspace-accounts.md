# An account per workspace

Status: designed on 2026-11-18, not built. TODO.md tracks it as "An account
per workspace".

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
  doesn't have it. Every way this design adds for a tab's account to change
  (a move to another workspace, a new workspace account, deleting a
  workspace) either keeps the tab on its account or asks first. The ways
  that exist today and stay unguarded here (a folder's variables changing,
  a folder deleted, a folder moved inside a workspace) are listed under
  "What this leaves alone"; the last check at launch catches them and
  anything else.
- Every new field in tabs.json is optional with a default. A file without
  them loads unchanged, and a file that sets no workspace account is
  written exactly as before.
- A running tab stays on the account it started on until it starts again,
  as it does today for folders (`Tab::account`, `Started`).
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
- `version` stays 1. Nothing else in the file changes. No tab and no
  folder gains a field.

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

What that costs, plainly: a claude tab of the Work workspace that sits in
no folder would not find its transcript under `~/.claude`, and an older
kennel starts `claude --session-id` there, an empty session with the same
id. The work transcript is untouched, and the tab keeps its session id in
tabs.json, so once the account is set again (on the workspace, or a folder)
it resumes as before, provided nothing was done in the empty session. No
transcript or tab is lost, but the session id is kept only that long: while
the tab runs on the wrong account kennel follows its session as it
changes (the lookups `Kennel::learn` in app.rs applies), so a `/clear`
there, or anything else that gives the tab another session id, replaces
the work session's id in tabs.json. The transcript stays on disk; the tab no longer
points to it, and it has to be found in the library under the work account.
The changelog says all of this in the same line as the one about
workspaces: an older kennel forgets a workspace's account, and runs its
loose tabs on kennel's own account until it is set again.

Tabs in a folder that sets its own account are not affected at all: the
folder's `env` is a field every older kennel knows.

## How the environment layers

A tab starts with, each on top of the one before:

1. kennel's own environment (with the variables `launch.rs` strips);
2. its workspace's `env`;
3. its folder's chain, outermost first, as `folders::env_of` does today;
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

- `folders::env_of(folders, folder, home)` becomes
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
workspaces as setters too:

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
  for home). Its tabs stay where they are.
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

- Account change: "Keep 3 tabs on default?" / "Their sessions are on the
  default account, and on work they would not find them. kennel keeps them
  on default: 2 in a folder called default, and the folder api keeps
  default too. New tabs in Work run on work. No tab closes." / "Change
  account".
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
next time it starts. The keep never stops, sleeps or restarts a tab.

### The last check, at launch

`Kennel::launch` gets one more check, for claude and codex tabs with a
session that aren't started fresh: when `sessions::find` doesn't find the
session under the tab's account but does under another account kennel
knows, the tab fails instead of starting an empty session with that id:
"Its session is on the work account (~/.claude-work), and this tab now runs
on default. Move it to a workspace or folder on work and press enter." It
catches a hand-edited file, a file saved by an older kennel, a folder whose
variables changed, a folder deleted or moved out of the folder that gave
its tabs their account (for sleeping and running tabs alike, since a
running one hits it when it next starts), and anything this design missed.
A session kennel finds under no account starts as it does today, since a new claude tab's id has no
transcript yet.

## Following the workspace

### New tabs

A new tab goes where it goes today (the workspace on screen, its folder if
any) and takes its place's account. The new tab dialog's line follows the
place: "claude will run on the work account, in ~/.claude-work". The line
shows once there is more than one account, as today.

### The picker and the library

When the workspace on screen sets an account, the picker (`alt+g`) and the
library open with `acct:work ` already typed, so its sessions show first,
and the chip under the field says so. A click on the chip, or backspace,
shows every account's sessions, as today. Only an empty open gets it: the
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
  its account.
- `--folder NAME` finds the folder in any workspace, as today. A folder it
  makes is made in the workspace on screen, under its account.
- `open SESSION` and `why --open` go through `place_for`.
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
- The strip: each segment of a workspace on another account starts with the
  same person mark, and hovering says "Work, on the work account
  (~/.claude-work)". `strip_fits` counts the mark, so a strip that no longer
  fits shows the switcher's chevron as today.
- "Move to workspace" in the tab menu names the account after each
  workspace that has one.
- Rows, the pane header's badge and the window title are unchanged: they
  already name the tab's account, and the tab's account is what matters.

## Settings and keys

Settings gains nothing. The account is a workspace's, set from the
switcher. The only new key is `a` in the switcher, above.

## What this leaves alone

- A folder's own environment dialog and its moves work as today.
- Three things that change a tab's account today still don't ask, for
  sleeping and running tabs alike:
  - changing a folder's variables (`submit_env` saves through
    `set_folder_env`);
  - deleting a folder (`delete_folder_here`): its tabs, pinned ones too,
    go to its parent or the top level and lose its variables;
  - moving a folder inside its workspace (`place_folder`: "Take out",
    up and down in the folder menu, dragging a folder onto or into
    another), when that takes it out of or into a folder that sets the
    variable. Only tab drops check today (`place_leaves_account`).
  The launch check stops all three from starting a tab empty.
  `keep_accounts` could ask there too later; TODO.md tracks it as "A tab
  loses its chat when its folder's account changes under it".
- Workspaces with no account look and behave exactly as today.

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
- PRIVACY.md: tabs.json keeps each workspace's environment and account
  name; why, log and usage read the accounts workspaces point to.
- TODO.md: the entry is ticked with what was tested. Its follow-ups (the
  launch check, if it isn't built with this; `keep_accounts` for a
  folder's variables changing and for folder deletes and moves; a
  `--workspace` flag if people ask) are already listed under it.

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
- the launch check fails a tab whose session is under another account kennel
  knows, and starts a new tab's session as before;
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
