# Race the agents

Status: a design, decided on 2026-11-18, and built on `feature-race` the
same day (src/race.rs, desktop/src/race.rs, desktop/src/ui/race.rs); in
testing until it has been used on a screen. Where the build differs: a
lane on another account sits in a folder of its own inside the race folder
carrying that account's variables (the record's `env` names the source
folder, or `space` the source workspace, and `folder` the one made for
it), a lane can run on a workspace's account as well as a folder's, a
keep picks only the commits home doesn't have yet and refuses a lane whose
merge picking can't rebuild, a race keeps once, the toast names `git reset
--keep` only after a keep of commits alone, "Start" after a restart types
the masked task the record keeps, the presets kennel has take no
task on their command line so only claude and codex race, and on Windows
`compare-race` starts with no key (every free `ctrl+shift` letter is taken)
and `toggle-race` is `ctrl+r`; on a Mac they are `shift+cmd+r` and
`alt+cmd+r`.

One task, typed once, starts in two to four tabs at the same time, each
running the agent you pick for it, each in a new Git worktree off the same
commit. When they are done, a compare view shows what each one changed, and
"Keep this one" brings the one you like into your branch.

This is not a new kind of tab and not a chat UI. Every racer is an ordinary
tab running the real `claude`, `codex` or preset CLI, with the task typed
into it the way the new tab dialog's task field already types it
(`launch::add_task`). It resumes by its session id, sleeps, wakes, brakes and
keeps undo's copies like any tab. The race itself is a sidebar folder with a
small record on it.

## Words

- **Race**: one task, its base commit, and its lanes. Stored on the sidebar
  folder that holds the lanes.
- **Lane**: one racer: an agent choice, a branch, a worktree folder, and the
  tab that runs there.
- **Base**: the commit every worktree starts from: what the folder had out
  when you pressed enter.
- **Home**: the checkout the race started from, where "Keep this one" puts
  the result.

## Starting a race

In the new tab dialog, beside "in a new worktree":

- **Race** (`toggle-race`, alt+r in the dialog) turns the one run choice into
  a list of lanes. It is offered when the folder is in a Git repository that
  is not a submodule (the same rule as `can_worktree`) and no session is
  being handed on. Off, the dialog is exactly as today.
- On, it starts with two lanes: the agent already chosen, and the other of
  claude and codex (or the same agent twice when only one is installed).
  "Add a lane" adds up to four; each lane past two has a remove button.
- Each lane's choice is a menu of what the dialog can already start with a
  task: claude, codex, each installed preset or custom agent that takes a
  task, and claude or codex on each other account a kennel workspace or
  folder sets (`Kennel::account_places` and `handoff::targets` list these
  for "Continue in…", once per config folder). An account is left out,
  and the dialog says why, while the race's place sets a variable that
  account's place doesn't (`Kennel::race_leaks`): the lane's folder sits
  inside the race folder, so it would start with that variable too, and an
  `ANTHROPIC_API_KEY` from Work would bill a lane labelled Personal to
  Work. kennel can set a variable for a tab but not take one away, so it
  doesn't offer such a lane. `CLAUDE_CONFIG_DIR` and `CODEX_HOME` don't
  count: the lane's folder sets those to what a tab on that account has.
  A shell
  is not a choice: there is nothing to type a task into.
- The task field is required; enter with it empty says "A race needs a task".
- The worktree switch shows on and can't be turned off. The branch field
  becomes the race's branch prefix, prefilled from the task
  (`race/fix-the-login-redirect`), and each lane's branch is the prefix plus
  its agent (`race/fix-the-login-redirect-claude`, `-codex`, `-claude-work`,
  `-claude-2` for a repeat). The full names show under the lanes. A name git
  or `check_branch` refuses is shown on that lane, as the worktree field
  does today; one that is taken gets the next free number before anything
  runs.
- **Side by side** (a switch, on by default): the lanes open in split view,
  one pane each, in the current workspace. The tabs that were on screen stay
  in the sidebar, as closing a pane always leaves them. Off, the first lane
  is focused and the others run in the sidebar.
- When the folder has uncommitted changes, one line says so: "Your
  uncommitted changes aren't in the race. Each lane starts from a1b2c3d."
  It does not stop the race.

Enter makes everything off the UI thread, with the dialog left open the way
a worktree is made today:

1. The race folder is created in the sidebar, named after the task's first
   line (cut to `sets::NAME_MAX`), inside the folder the dialog would have
   put the tab in. Its record, with every lane's branch and path, is saved
   to tabs.json **before** git runs, so a kennel that stops halfway knows
   which worktrees it made.
2. `git worktree add -b BRANCH PATH BASE` for each lane, one after another,
   paths from `git::worktree_path`. `add_worktree` gains a `base` argument
   (today it always takes HEAD), so every lane gets the same commit even if
   HEAD moves while the others are made.
3. If any one fails, the ones already made are removed (`remove_worktree`,
   never `--force`: they are fresh, so git agrees), their branches deleted
   (each still points at the base, so no commit is lost), the folder and its
   record go, and the dialog shows git's message on the lane that failed.
   No agent has started. All or nothing.
4. Then each lane's tab starts in its worktree with the task, as a single
   worktree tab does now.

## While it runs

The race folder's row shows the race's state on the right, in the same
place and style as a folder's counts: "2 of 3 done". Each lane's row is its
ordinary tab row, with its status marks.

Lane states, worked out from what kennel already knows, never stored:

| State | When |
|---|---|
| Starting | Its worktree is being made, or its tab waits for undo's first copy. |
| Running | Its agent is in a turn. |
| Done | Its agent finished a turn and waits on you (the status that rings the bell today). It goes back to running if you type to it again. |
| Failed | Its program exited without a turn ending, or its tab failed to start. Retry works as on any tab. |
| Closed | Its tab was closed. The worktree and the transcript are still there, so it still compares. |
| Gone | Its worktree folder is gone. Shown, never compared. |
| Kept / set aside | After "Keep this one". The only lane state stored. |

When every lane is done or failed, kennel shows one toast, "fix the login
redirect: all 3 done", with "Compare". Nothing else rings or moves for the
race; each tab's own bell and notifications work as before.

## Compare

Opened from the toast, the race folder's menu ("Compare"), or
`compare-race` from any lane's tab. It can be opened while lanes still run;
those show as running and fill in when they finish. It is an overlay drawn
like the timeline, from the same pieces: `receipts.rs` and `receipt.rs` for
the facts, the timeline's file list and diff drawing for the files.

One row per lane, in the order they were added:

- agent mark, label and account ("claude · work"), and its state
- files added, edited and deleted, and lines added and removed
- commands it ran, and how long it took (first prompt to last change or
  command)
- its share of its own account's 5-hour window (`receipt::Window`), with the
  account named when lanes are on different ones
- commits on its branch since the base, and whether it has uncommitted
  changes

Files and lines come from Git in the lane's worktree, read only: `git diff
--numstat BASE` plus the untracked files that aren't ignored. That is what
"Keep this one" would bring over, whether or not undo is on. Commands, time
and usage come from the lane's transcripts (found by the worktree path, so a
closed tab still counts) over the turns since the race started, the way a
receipt reads one turn.

Enter (or a click) on a row opens its files with their diffs against the
base, in the timeline's diff view. "Copy receipts" copies every lane as one
Markdown receipt each, under the task. "Go to tab" focuses the lane's tab.

## Keep this one

On a lane's row. It asks first, naming exactly what will happen:

> Keep codex's work in ~/api on main?
> [x] Cherry-pick its 2 commits
> [x] Apply its uncommitted changes (5 files)

A box shows only when the lane has that kind of change; both start ticked.
A lane with neither has nothing to keep and says so.

Before anything is written:

- Home must have no uncommitted changes to tracked files and no merge,
  rebase or cherry-pick in progress. Otherwise: "Commit or stash your
  changes in ~/api first." Nothing in home is ever overwritten.
- The confirm names the branch home has out now. If it is not the one the
  race started from, the line says so ("~/api is on other-branch now, not
  main") and keeping goes onto what is out.
- kennel writes `refs/kennel/race/ID/before` at home's HEAD, only while
  there is none: a race keeps once, so a second keep can't move it. After a
  keep of commits alone, what home was is one `git reset --keep` away, and
  the toast after says so. After changes are applied it names no command:
  `reset --keep` leaves applied changes in place, or refuses when a file it
  resets has them.

Then, off the UI thread, in home:

0. Before the cherry-pick, every file those commits add or change is
   looked for in home. git refuses to write over an untracked file but writes over an
   ignored one (an agent's `git add -f .env`, or a commit that takes a
   line out of `.gitignore` and adds the file) as if it weren't there, and
   a failed keep's `reset --keep`, or the one the toast suggests, then
   deletes it. A changed one counts too: if home stopped tracking a file
   the lane changed (and now ignores your own copy of it), the cherry-pick
   writes the lane's copy over yours before it stops on the modify/delete
   conflict, and the abort deletes it. So if home has such a file
   untracked or ignored, or a file
   or link where the commits put a folder, nothing is kept and kennel
   names it. Where the commits put a file (or anything) at a path home
   has a folder, `git ls-files --others --directory --no-empty-directory`
   in that folder must list nothing: a commit that turns a tracked folder
   into a file takes the folder away, and the ignored or untracked files in
   it, which no commit holds, with it.
1. `git cherry-pick --allow-empty` of the commits `git rev-list --reverse
   --right-only --cherry-pick --no-merges HEAD...TIP ^BASE` lists, when
   ticked: the lane's own commits, none home has by id or as the same
   change, so a lane that rebased onto home or merged it copies nothing
   home has. A lane with a merge home doesn't have keeps only when home's
   HEAD is in its history, and then the result must equal the lane's tip;
   otherwise nothing is kept and kennel says to merge the branch by hand.
   On a conflict, `git cherry-pick --abort`, home is as it was, and kennel
   says which commit conflicted.
2. The lane's uncommitted changes (`git diff --binary HEAD` in the lane,
   with its untracked files), applied with a plain `git apply` after `git
   apply --check`. A plain apply never touches home's index and writes no
   file when any part doesn't fit. It refuses to add a file home already
   has, ignored ones too, but it changes or deletes whatever is on disk
   without asking git whether home tracks it. So first every path the
   patch touches, deletes included (`git diff --cached --name-only -z`
   through the same index), gets step 0's check against home as step 1
   left it: on disk but not tracked at that HEAD, under a file or link
   home doesn't track, or a folder with untracked or ignored files in it
   means nothing is kept and kennel names the file, with step 1's commits
   taken back as below. If they don't apply, the commits from step 1 are undone
   with `git reset --keep` to the `before` ref (home was clean, and only
   kennel's own new commits go), and kennel says which file refused. If
   git refuses that reset, kennel says the commits are still there instead
   of that nothing changed. A failed keep removes the `before` ref again.
   Applied changes are left uncommitted in home, for you to read and commit.

The lane is marked kept and the others set aside. The lanes' worktrees,
branches and tabs are untouched until the next question.

### Tidying up

Right after a keep, kennel asks once (and the race folder's menu offers it
again later):

> Remove the other worktrees?
> [x] race/…-claude: no changes left
> [ ] race/…-claude-work: 3 uncommitted changes, kept
> [ ] race/…-opencode: still running

- Ticked lanes: the tab is closed (its transcript stays where its CLI keeps
  it, and the tab is in "Reopen the tab you closed" like any closed tab), and
  `git worktree remove` without `--force` removes the folder. Git refuses a
  worktree with changes or untracked files; that refusal is shown, never
  overridden.
- A lane with uncommitted changes starts unticked and can't be ticked: its
  work is not deleted from here. A running lane starts unticked; ticking it
  stops its agent, said in the row.
- A branch is deleted only when it still points at the base (nothing on
  it). A branch with commits is kept, and the question says it stays.
- The kept lane's worktree is not offered: its uncommitted changes are still
  there, and it goes the way any worktree goes, from the branches menu.

The race folder stays, with the kept lane's tab, until you delete it like
any folder.

## Stored

All optional, written only for a race, so a tabs.json without one is written
exactly as before. On the folder (`src/folders.rs`), a new `race`:

```json
{ "id": "c41…", "name": "fix the login redirect",
  "race": {
    "task": "Fix the login redirect …",
    "home": "/home/me/api",
    "base": "a1b2c3d…",
    "branch": "main",
    "started": 1763460000,
    "lanes": [
      { "branch": "race/fix-the-login-redirect-claude",
        "path": "/home/me/api-race-fix-the-login-redirect-claude",
        "agent": "claude" },
      { "branch": "race/fix-the-login-redirect-claude-work",
        "path": "…", "agent": "claude", "env": "9d0…" }
    ],
    "kept": 0 } }
```

- `task`: masked the way receipts mask prompts, for the compare view's title
  and receipts after the tab's own copy is gone.
- `branch`: none when home was on a detached HEAD.
- lane `env`: the id of the kennel folder whose variables the lane starts
  with, for a lane on another account; `space`, the id of the workspace,
  for a lane on a workspace's account. The lane's tab sits in the race folder
  but launches with that folder's variables over the race folder's own,
  which, since such a lane is offered only when the account sets every
  variable the race's place does, are exactly a tab there's. If
  that folder is deleted, the lane falls back to the race folder's, and the
  tab's existing `account` field still stops it from starting blank under
  another account (`launch::moved_from`).
- `kept`: the index of the kept lane; none until a keep.

A tab belongs to a lane by its cwd matching the lane's path, so no tab field
is added and a lane's tab moved to another folder still counts.

An older kennel loads the file unchanged: it sees an ordinary folder of
ordinary worktree tabs and ignores `race`. If it writes tabs.json again the
race record is dropped, but every tab, worktree, branch and transcript is
still there; only the compare view is lost.

## Quitting and restarting

- Quitting mid-race is quitting with tabs running, as today: the quit
  question, `mid-turn.json`, and each lane resuming by its session id in its
  worktree at the next start. The race record reloads with the folder and
  states are worked out again.
- Stopped while worktrees were being made: the record lists every lane, but
  some have no tab. On load those lanes show as failed, "kennel stopped
  before it started", with "Remove" (the same rules as tidying up) and
  "Start" (opens the lane's tab with the task, as step 4 would have; the
  task as the record keeps it, masked). "Remove" there asks about that lane
  alone.
- A lane worktree deleted by hand shows as gone; a home deleted by hand
  makes "Keep this one" say why it can't.

## Keys

In `desktop/src/keys.rs`, with defaults on every system and the clash tests:

- `toggle-race`, in the new tab dialog: alt+r, beside alt+b for the
  worktree.
- `compare-race`, from a lane's tab: alt+shift+r on Linux and Windows, and
  the macOS key picked from the table's free ones the same way.

Both in the key sheet (help.rs), shown through `keys::first`. Inside the
compare overlay the keys are fixed, as in the timeline: arrows move, enter
opens a lane's files, esc closes.

## Not in this

- `kennel-desktop open --task … --race claude,codex`: the doorbell message
  would need a new field. A follow-up once the dialog's race is used.
- Picking a winner for you, scoring, or running tests on each lane. kennel
  shows what each did; you decide.
- Racing without Git (copies of the folder instead of worktrees).
- More than four lanes: split view shows four.

## Tests

Core (`cargo test -p kennel`), each in a throwaway repo with git, a fake
`HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME`, and stand-in agents:

- tabs.json: a race round-trips; a file from before races loads unchanged
  and is written byte for byte as before; a hand-edited race with a bad
  `kept`, a missing lane path or an `env` naming no folder loads without
  costing the file.
- Making lanes: all lanes start at the base even when HEAD moves between
  them; a failure on the third lane removes the first two worktrees and
  branches and leaves the repo as `git worktree list` and `git branch` had
  it; a taken branch name gets the next number.
- Compare facts: added, edited, deleted, binary and untracked files and
  their lines against the base, for a lane with commits, one with only
  uncommitted changes and one with both.
- Keep: a lane that rebased onto home, merged it, or cherry-picked its
  commit brings only its own commits; a merge picking can't rebuild keeps
  nothing; a second keep is refused and the first `before` ref stays; a
  failed keep leaves no ref; the undo command is named only after commits
  alone, and works there; a reset git refuses is said.
- Keep: commits only, changes only, both; a conflicting cherry-pick leaves
  home's HEAD, index and files exactly as before; changes that don't apply
  after commits did leave home as before too; a dirty home is refused before
  any git command that writes; home on another branch keeps onto it.
- Tidy: a lane with uncommitted or untracked files is never removed; a
  branch with commits is never deleted; a branch at the base is.
- A property test that runs random lanes (edits, commits, untracked files,
  deletes) and a random keep, and checks that home after equals home before
  plus exactly the kept lane's changes, or home before when the keep fails.

Desktop (`cargo test -p kennel-desktop`):

- Lane states from stand-in agents that finish a turn, fail, and are closed.
- Restart halfway: a record with lanes and no tabs loads as failed lanes
  with "Remove" and "Start".
- KENNEL_DEMO steps `race`, `race-add`, `race-start`, `compare`,
  `compare-open`, `keep` and `tidy`, with stand-in agents, for screenshots of
  every surface in a headless compositor on Linux and on a Mac.

## Docs

desktop/README.md (a "Race" section), help.rs (the two keys), CHANGELOG.md
(one Added line), PRIVACY.md (kennel stores the race record in tabs.json and
reads each lane's worktree with Git and its transcripts; it writes to your
repository only on "Keep this one" and "Remove", and only what the question
listed), and TODO.md (the race line moves from "Not built yet" to done, with
the checks that need a screen).
