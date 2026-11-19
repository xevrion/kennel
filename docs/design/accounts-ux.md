# Accounts without variables

Status: a design, decided on 2026-11-19 on `feature-accounts-ux`, and
built there the same day; unit tested on a Mac, not yet tried on a real
screen. TODO.md says what of it is left ("Accounts by name on a real
screen"). It builds on workspace-accounts.md (which is built) and takes in the
TODO item "Pick the account per tab".

Today a second Claude or Codex account works, but only for someone who
knows to type `CLAUDE_CONFIG_DIR=~/.claude-work` into a folder's or a
workspace's environment. This design lets someone with two or three Claude
plans (and maybe a Codex account or two) set them up, see them, and move
work between them without ever typing a variable.

The case it is for: a personal Max plan, a company Team seat and a client's
seat. The person wants every account in one place, to start a tab on any of
them, and to go on with a task on another account when one runs low.

## Rules that never bend

Everything in workspace-accounts.md still holds. On top of it:

- kennel never reads a login, and never writes inside an account folder.
  Signing in is the agent's own first run (`/login` in claude, codex's sign
  in screen), in a tab, typed by the person.
- A session never moves accounts. "Switching" a tab's account means a new
  tab on the other account, handed the task the way "Continue in…" does
  now. A running tab stays on the account it started on.
- Nothing switches on its own. Every offer is one click that opens the
  hand-off dialog with the brief shown; `enter` starts it.
- Every new field is optional with a default, and a file without them loads
  unchanged. With no account added, kennel looks and behaves as today.
- Finding accounts on disk reads folder names only: the entries of the
  home folder and whether a candidate holds `projects/` (claude) or
  `sessions/` (codex). No file is opened until the person adds the account.

## One new idea: a tab can pick its account

Today a tab's account comes only from where it sits (its workspace and its
folders). That is why switching needs a folder. This adds one optional
field on a tab, the account picked for it alone, which wins over its
place's:

```json
{ "name": "fix login", "provider": "claude",
  "chosen_account": "~/.claude-work" }
```

| Field | Type | Default | Meaning |
|---|---|---|---|
| `chosen_account` | string (a path, `~` for home) | none | The agent's account folder for this tab only. None follows its place. Skipped when none. |

- It is written only when it differs from the place's account. Picking the
  place's own account clears it, so a tab follows its folder again.
- Moving a tab with one never changes its account, so it asks nothing.
  `Kennel::account_shifts`, the trial and the keeps read the tab's account
  through one helper, `Kennel::tab_env(tab)` (its place's variables with the
  chosen account over them), so they never disagree.
- An empty or relative value loads as none.
- An older kennel drops the field when it saves. The tab then sits on its
  place's account, and the launch check (`TabSpec::account`, the account it
  last ran on) fails it with "This session is in ~/.claude-work…" instead
  of starting an empty session. A tab that never ran just starts on the
  place's account there. The changelog says this.

## What kennel remembers about accounts

In `desktop.json`, both optional, both kept by an older kennel that has
`unread` (prefs.rs):

```json
"accounts": [
  { "name": "work", "claude": "~/.claude-work", "codex": "~/.codex-work" },
  { "name": "acme", "claude": "~/.claude-acme" }
],
"default_account": { "claude": "~/.claude-work" }
```

- `accounts`: names for account folders the person added, each with a
  claude folder, a codex folder or both. One folder belongs to one entry. An
  entry with neither, a relative path, or a folder another entry has, is
  left out when loading (and kept as written by `unread`).
- `default_account`: where tabs run that no workspace, folder or tab sets
  an account for, per agent. None (the default) is kennel's own
  environment, as today.

### How the environment layers now

1. kennel's own environment;
2. `default_account`, as `CLAUDE_CONFIG_DIR` and `CODEX_HOME`;
3. the workspace's `env`;
4. the folder chain, outermost first;
5. the tab's `chosen_account`;
6. what kennel adds for the tab (`KENNEL_*`, the status line bridge).

`folders::env_at` takes the default as one more argument (core stays free
of prefs). An empty `CLAUDE_CONFIG_DIR=` on a workspace or folder still
means kennel's own account, so "the account in `~/.claude`" stays reachable
under a different default.

Changing `default_account` is a workspace account change for every
workspace that sets none, so it goes through the same trial and the same
question ("Run new tabs on work?" with the keeps), and nothing changes
until yes.

### Names

`AccountLabels::new` takes the added accounts too. An account's name is,
first found wins:

1. the name in `accounts`;
2. then the order workspace-accounts.md gives (typed on a workspace or
   folder, then their names);
3. else `default` for kennel's own while it is also the default for new
   tabs, and its folder's name otherwise ("claude");
4. else the folder's name without its dot and its agent's prefix:
   `~/.claude-work` is "work".

Then `unique`, as today. Renaming in the Accounts page writes the entry in
`accounts` (adding one for an account only a folder named), and the folder
environment dialog's "Account name" field edits that same entry when there
is one, so each account has its name in one place.

`Kennel::accounts()` lists added accounts too, so the picker, the library,
`acct:`, the meter, the usage popover and the brake know them with no tab
open.

## Settings › Accounts

A new section, between Agents and Keys. One row per account kennel knows:
kennel's own, every added one, and every one a workspace, folder or
running tab uses. Each row says:

- the name, and "New tabs" on the one `default_account` points to (kennel's
  own when unset);
- its folders, `~/.claude-work` and `~/.codex-work`;
- what uses it: "Workspace Work · folder api · 3 tabs", or "Not used yet";
- its last known usage per agent, from what kennel already has
  (`claude_limits`: the status line's report, else the one entry of
  `.claude.json` it reads today; codex's limits as the popover gets them):
  "5h 42% · week 12% · 20 min ago", "No usage yet" when there is none;
- when its folder holds no `projects/` (or `sessions/`) yet: "Not signed in
  yet" with "Open a tab to sign in". This is the folder's shape, not its
  login.

Buttons on each row: rename (pencil), "Use for new tabs", "Open a tab" (a
claude tab on it, codex when it only has codex), and a menu with "Use for a
workspace…" (the switcher's account list in reverse: pick the workspace)
and "Remove from kennel". Remove is there only for an added account nothing
uses, never deletes the folder, and says so: "kennel forgets work. Its
folder and sessions stay in ~/.claude-work."

Below the rows, when there are any, "Found on this computer": each claude
or codex folder in the home folder named `.claude-*`, `.claude_*`,
`.codex-*` or `.codex_*` that holds `projects/` or `sessions/` and that
kennel doesn't know yet, by its folder only ("~/.claude-acme"), with "Add"
(the name filled in as above, editable). A claude and a codex folder with
the same suffix are offered as one account. The look runs off the UI
thread when the page or the first run opens, never on a timer.

At the foot: "Add account…".

The switcher's account list (`Overlay::Accounts`) keeps its job, picking an
account for a workspace or folder, and lists added accounts too. Its last
row becomes "Add account…"; the variables stay one step away in
"Folder environment…".

## Add account

A small dialog: "Add a Claude account". One field, the name. Under it, as
you type: "kennel will start claude with its settings in ~/.claude-work",
and a choice of agent when Codex is installed ("Claude", "Codex", "Both").

- The folder is `~/.claude-<name>` (`~/.codex-<name>`), the name lowercased
  with spaces as `-` and anything but letters, digits, `-` and `_` left
  out. An empty result keeps "Add" off.
- A folder that is already an account kennel knows: "work already uses
  ~/.claude-work". One that exists but kennel doesn't know is used as it is
  (it may be an account made by hand).
- "Add and sign in" adds the entry and opens a claude tab on it (loose in
  the workspace on screen, with `chosen_account` set), in the home folder.
  Its pane shows one line until the account has a session: "Sign in to
  this account: claude asks the first time, or type /login". kennel types
  nothing.
- **Claude:** kennel creates nothing; claude makes the folder and fills it
  on its first run.
- **Codex:** codex refuses to start when `CODEX_HOME` names a folder that
  doesn't exist (it resolves the path before anything else). So for codex,
  and only after "Add", kennel makes that one empty folder, nothing inside
  it, only when it is missing, and never removes it. This is a folder the
  person just named in kennel, not an existing tool's config, so it fits
  "never touch other tools' files"; PRIVACY.md says it. **The owner's call**:
  if it doesn't fit, the dialog shows `mkdir ~/.codex-work` to run instead.

## Switching from a tab

The account badge in the pane header and the account name on a row (shown
once there is more than one account) become buttons. They open the account
menu, which is also "Account" in the tab menu and the key
`switch-account` (keys.rs, "Switch this tab's account": `alt+shift+l` on
Linux, beside `alt+l` for usage, `ctrl+shift+f4` on Windows, `alt+cmd+l` on
macOS; all three to be checked by the key tests).

For a claude tab on work, with personal and acme added:

- a header line: "On work · 5h 84% · week 40%";
- "Continue on personal · 12% used", "Continue on acme · 3% used": opens
  the hand-off dialog for this session with that account picked;
- "New tab on personal", "New tab on acme": an empty tab beside this one
  (same folder) with `chosen_account`;
- "Move api to another account…": the folder's account list, with its
  questions, when the tab's account comes from a folder; "Put Work on
  another account…" when it comes from the workspace; nothing when it is
  the tab's own pick, which instead gets "Follow api's account" (clears
  `chosen_account`, asking first when the tab has a session there).

A tab with no session yet (never ran, or a shell) gets "Run on personal"
instead of "Continue on…", which just sets `chosen_account` before it
starts. Codex tabs list codex accounts; custom agents and shells have no
menu.

### Continue in… with accounts

`hand_off_targets` gains one target per added account of the agent (and
the other agent's), each account once, as now. A target from an added
account opens the new tab beside the source, in the source's folder, with
`chosen_account`, so it finds the edits the session left. Places that set
the account come first, as today; an account reached by a place opens
there.

When the target account has no session yet (not signed in), the dialog
says "personal has no sessions yet. Sign in in the new tab, then the task
goes in", and kennel types the brief once the agent says it is ready (the
path Windows uses already), rather than passing it on a command line claude
may drop on its way through sign in.

## Offers when an account runs low

kennel already sends one notice per window that reaches 80%
(`check_alerts`). When that notice is for an account with a claude or codex
tab at work (the open tab if it is on it, else the one with the biggest
share), and another account of the same agent has room, the toast carries
one action:

"work is at 84% of its 5-hour window · Continue fix login on personal (12%
used)"

- Room means both its windows under 50%, from figures kennel has. A window
  whose reset time has passed counts as 0%. An account with no figures is
  not offered (kennel can't tell), and the menu shows it without a number.
- The best one: least used in the 5-hour window, then the week.
- The same action goes on the toast for a tab stopped at its limit (today's
  `offer_hand_off`, which then names the account), on the brake's toast
  ("Braked fix login. … · Continue on personal"), and in the inbox entry.
  The brake's toast loses its "Open inbox" action only when it gets this
  one.
- `Act::ContinueOn(tab, account)` opens the hand-off dialog with the
  account picked. Nothing starts until `enter`.
- At most one such offer per account per window, as the notice is.

## The new tab dialog

When the chosen agent has more than one account, the account line becomes
a row: "Account: work, in ~/.claude-work · Change". "Change" (tab reaches
it, `enter` opens it) opens the same list as the account menu, accounts
only. It starts on the place's account (tab's folder, workspace, kennel's
default). Picking another sets `chosen_account` on the new tab; picking the
place's clears it. A project set opened from the dialog ignores it, since
the set carries its own variables.

## First run

When the welcome opens and the look finds claude or codex folders beyond
kennel's own, it adds a card under the sessions: "kennel found 2 more
Claude accounts on this computer", each with its folder and a name field
filled in ("work", "acme"), and "Add them" / "Not now". It shows once
(`prefs.seen`, "accounts-found"); Settings › Accounts offers the same any
time. People who used kennel before don't get the card, only the section.

## Edge cases

- An added account's folder is gone: its row says "Folder not found", new
  tab lists mark it, and Continue on it isn't offered. A tab on it with a
  session fails at launch as today.
- kennel started with `CLAUDE_CONFIG_DIR` set: kennel's own account is that
  folder; `~/.claude` can be found and added like any other.
- Two entries for one folder (a hand edit): the first wins, the rest stay
  in the file unread.
- An account used by a workspace and added under another name: the added
  name wins and the switcher row says it.
- Removing a workspace's or folder's account variables never removes the
  added account; it stays listed as "Not used yet".
- Windows and macOS: the folders are `%USERPROFILE%\.claude-work` and
  `~/.claude-work`, the same code; nothing here is per system.

## Tests

- core: `env_at` with a default and a chosen account in every layer
  order; `AccountLabels` names from `accounts`, the prefix rule, and
  `default` only while it is the default; discovery on a fake home
  (folders with and without `projects/`, a file named `.claude-x`, a
  symlink, a codex pair) reading no file.
- app: a tab with `chosen_account` keeps its account across moves and asks
  nothing; changing `default_account` asks and keeps; an older kennel's
  save (field stripped) fails the tab at launch rather than starting it
  empty; `Follow api's account` asks when the session would be lost.
- desktop.json: a file without the fields loads to defaults; a bad entry
  is left out and saved back as written.
- hand-off: targets from added accounts open beside the source with
  `chosen_account`; an unsigned account types the brief once ready.
- offers: the 80% notice picks the best account, skips ones without
  figures or with a window over 50%, and fires once per window; the brake's
  toast carries it.
- the add dialog: name to folder, clashes, codex makes its one empty
  folder and claude none, in a throwaway home.
- KENNEL_DEMO steps `accounts`, `account-add=NAME`, `account-menu` and
  `accounts-found` for screenshots.

## Docs

desktop/README.md gets "Accounts" before "Accounts per workspace and
folder" (which keeps the variables for those who want them); help.rs the
key; CHANGELOG.md lines; PRIVACY.md the two `desktop.json` fields, the look
at folder names, and the one empty codex folder; TODO.md marks "Pick the
account per tab" as folded in here and lists what is left on a real screen.

## Build order

1. `accounts` and `default_account` in desktop.json, labels, Settings ›
   Accounts, the look on disk.
2. `chosen_account` on tabs, the new tab dialog's row, the account menu and
   its key.
3. Add account, with its sign in line.
4. Hand-off targets from added accounts and the low-account offers.
5. The first run card.
