# Split view and workspaces

Status: built in five stages and covered by automated tests, but nobody
has used it on a screen yet; TODO.md lists the checks that need one, and
"As built in stage 4" below says where workspaces differ from this design.
Decided on 2026-11-16: kennel shows up to four tabs at once in a simple grid, and
workspaces become a layer above folders. Each workspace has its own folders,
tabs and split layout, and the tabs you have today land in one called
"Main".

This is not a terminal multiplexer. There is no nesting, no layout language,
no config file for panes and no remote attach. A pane is a place on screen
where one tab is drawn; the tab, its session and its program are the same
ones the sidebar has always had.

## What you get

- Up to four tabs on screen at once: an agent beside its dev server, or
  three agents in three projects you want to watch together.
- The sidebar shows which tabs are on screen and which one has the keys.
- Drag a tab from the sidebar, or a pane by its header, and the pane area
  shows what the layout will look like if you let go there, before you do.
- Workspaces: "Client work", "Side project", "Main". Switching slides the
  sidebar and the panes over to the other set. Each keeps its own folders,
  tabs and layout, and its agents keep running while you are elsewhere.
- Nothing about a session changes. A tab in a pane resumes by its exact id,
  sleeps, wakes, brakes and keeps undo's copies exactly as it does today.

## Words

- **Tab**: as today. One program, at most one session, one row.
- **Pane**: one place in the grid of the current workspace. It shows one
  tab, or a card for a tab that sleeps, exited or failed.
- **On screen**: a tab is in a pane of the current workspace.
- **Focused**: the one pane that has the keys. Its tab is `Kennel::active`,
  exactly as the one visible tab is today. Every feature that says "the tab
  you are on" means this one.
- **Workspace**: a named set of folders, tabs and a layout. In code it is
  `Space` (src/spaces.rs), because `Workspace` is already the window's view
  (ui/workspace.rs). The UI says "workspace".

## Rules that never bend

- A tab is in at most one pane, in one workspace. A tab's terminal is drawn
  in one place, so a session can never end up with two CLIs on it because of
  panes. Showing a tab that is already in another pane moves focus to that
  pane instead of drawing it twice.
- Opening a session that already has a tab, in any workspace, goes to that
  tab (switching workspace if it has to), as `Kennel::tab_for` does today.
- Closing a pane never closes, sleeps or stops its tab. Deleting a workspace
  never closes a tab: its tabs and folders move to another workspace.
- Every new field in tabs.json is optional with a default. A tabs.json from
  an older kennel loads unchanged into "Main", with one pane.
- Nothing ticks at rest. Every motion here is a spring that runs only while
  something moves, and `motion::calm` turns each one into a cut.
- Colors from `Tokens`, sizes from style.rs through `style::px`, shared
  pieces from controls.rs. Keys through keys.rs with defaults on all three
  systems, shown in help.rs. No platform code outside the platform modules.

## Data model and migration

### What tabs.json gains

All of it is optional. `version` stays 1: every field is additive, and an
older kennel ignores what it doesn't know (see below).

```json
{
  "version": 1,
  "active": 4,
  "workspace": "6f1d…",
  "tabs": [
    { "cwd": "/home/me/api", "provider": "claude", "session": "…", "pane": 0 },
    { "cwd": "/home/me/api", "provider": "shell", "session": null, "pane": 1 },
    { "cwd": "/home/me/site", "provider": "codex", "session": "…",
      "workspace": "6f1d…", "folder": "a2c…", "pane": 0 }
  ],
  "folders": [
    { "id": "a2c…", "name": "Client", "workspace": "6f1d…" }
  ],
  "workspaces": [
    { "id": "0b7e…", "name": "Main",
      "columns": [ { "width": 0.6 }, { "width": 0.4 } ], "focus": 0 },
    { "id": "6f1d…", "name": "Client work" }
  ]
}
```

New fields, exactly:

| Where | Field | Type | Default | Meaning |
|---|---|---|---|---|
| top level | `workspaces` | list of `Space` | empty: one workspace, "Main", one pane | The workspaces, in switcher order. Skipped when it would say only the default. |
| top level | `workspace` | string | the first workspace | The one on screen. Skipped for the first. |
| tab | `workspace` | string | the first workspace | Skipped for the first. |
| tab | `pane` | integer 0 to 3 | none: not on screen | Its place in its workspace's layout, in reading order (below). |
| folder | `workspace` | string | the first workspace | Only on top-level folders; a folder inside another is in its parent's. |
| `Space` | `id` | string (uuid) | required | |
| `Space` | `name` | string | required | Never empty; an empty rename keeps the old name. |
| `Space` | `columns` | list of `Column` | empty: one pane | Left to right. |
| `Space` | `focus` | integer | 0 | The pane that had the keys when you left it. |
| `Column` | `width` | number | an even share | Its share of the pane area's width. |
| `Column` | `split` | number | none: one pane | Two panes stacked; the top one takes this share of the height. |

In Rust, on the core types (src/state.rs, src/folders.rs, a new
src/spaces.rs), each with `#[serde(default, skip_serializing_if = ...)]` the
way `pinned`, `above` and `parent` already are:

```rust
// TabSpec
pub workspace: Option<String>,
pub pane: Option<u8>,
// Folder
pub workspace: Option<String>,
// State
pub workspaces: Vec<Space>,
pub workspace: Option<String>,

pub struct Space { pub id: String, pub name: String, pub columns: Vec<Column>, pub focus: u8 }
pub struct Column { pub width: f32, pub split: Option<f32> }
```

`None` always means the first workspace in the list, so the tabs of Main
never carry the field. Save works it out from what is in memory each time,
so reordering workspaces writes the right ids without any migration step.

### The layout

A layout is one to three columns side by side, and each column holds one
pane or two stacked. Four panes at most. That covers one pane, two or three
side by side, two stacked, one big pane beside two stacked (either side) and
a 2 by 2 grid. It is one fixed level, not a tree: nothing nests inside a
pane.

Panes are numbered in reading order, column by column, top to bottom:

```
one        two columns     three columns       big left        2 by 2
+-----+    +----+----+     +---+---+---+       +----+----+     +----+----+
|  0  |    | 0  | 1  |     | 0 | 1 | 2 |       |    | 1  |     | 0  | 2  |
|     |    |    |    |     |   |   |   |       | 0  +----+     +----+----+
+-----+    +----+----+     +---+---+---+       |    | 2  |     | 1  | 3  |
                                               +----+----+     +----+----+
```

A tab's `pane` names its place. A workspace's panes are exactly the places
its layout has, and every one of them holds a tab.

### Loading, and a hand-edited file

`state::parse` tidies, as `folders::tidy` and `folders::arrange` do today,
so the file says what the window shows:

- A tab or folder naming a workspace that isn't there is in the first.
- A tab in a folder is in that folder's workspace; a nested folder is in its
  top folder's. A loose tab's `above` naming a folder of another workspace
  is cleared.
- Widths that are zero, negative or don't add up are made even; a `split`
  outside 0.1 to 0.9 becomes 0.5. More than three columns, or more than four
  places, keeps the first ones.
- A place no tab claims is dropped and the layout closes up around it. Two
  tabs claiming one place: the first in file order keeps it. A `pane` past
  the end is cleared.
- `focus` past the end is the last pane. If the current workspace's active
  tab has a pane, `focus` is that pane.
- The tabs of each workspace are kept together, workspaces in list order,
  and inside each one in sidebar order as `folders::arrange` keeps them. So
  every folders function keeps working on one workspace's slice of the list,
  with that workspace's folders.
- `active` is a global index, as today, and always a tab of the current
  workspace when it has any.

### An older kennel reading a newer file

`Disk`, `TabSpec` and `Folder` have no `deny_unknown_fields`, so an older
kennel loads the file, shows every tab of every workspace and every folder
in its one sidebar, and resumes each session as before. Nothing is lost:
the tabs, sessions, folders and their variables are all fields it knows.

It does drop what it doesn't know when it saves. The next newer kennel then
finds everything in Main with one pane, which is a correct file. The
changelog says so: going back to an older kennel forgets workspaces and
splits, never tabs.

### The TUI

The TUI shares tabs.json and is built from the same core types, so it reads
and writes the new fields without touching them: it shows every tab in one
list, as an older kennel would, but saves `workspace`, `pane` and
`workspaces` back as it found them. A test holds it to that.

### Recently closed

`closed.json` stores a `TabSpec`. Closing clears its `pane` and keeps its
`workspace`; reopening brings it back to that workspace if it still exists,
otherwise to the current one, and into the focused pane.

### Stage 1 tests

Named as sentences, in src/state.rs, src/spaces.rs and desktop/src/app.rs,
all against throwaway state folders:

- `a_file_from_before_workspaces_loads_into_main_with_one_pane`
- `one_workspace_with_one_pane_is_written_exactly_as_before` (byte for byte)
- `workspaces_panes_and_widths_round_trip`
- `an_older_kennel_keeps_every_tab_of_a_newer_file` (parse with a copy of
  today's `Disk` and `TabSpec`, save, load again: every tab, in Main)
- `a_hand_edited_layout_is_tidied` (each case in the list above)
- `a_folders_tabs_are_in_the_folders_workspace`
- `each_workspaces_tabs_stay_together_in_sidebar_order`
- `deleting_a_workspace_moves_its_tabs_and_folders_and_closes_none`
- `moving_a_tab_to_another_workspace_takes_it_out_of_its_pane`
- `a_session_open_in_another_workspace_is_shown_not_opened_again`
- `a_reopened_tab_goes_back_to_its_workspace`
- `the_tui_saves_workspaces_it_does_not_show`
- A property test in src/spaces.rs, in the style of undo's: random splits,
  closes, swaps, drops, moves between workspaces, closes of tabs and
  deletes of workspaces, checking after each step that no tab is in two
  panes, every pane has a tab, no layout has more than four panes or three
  columns, widths add up to 1, and no tab was lost.

## Panes on screen

### Layout and sizing

`ui/panes.rs` turns the current workspace's layout and the pane area's
bounds into one rectangle per pane, in pixels. The pane area is what
`pane_width` gives today: the window less the docked sidebar, its divider
and the frame's margins. Panes are separated by hairlines
(`style::hairline`), with the same `bg_pane` either side, so splits look like
one surface divided, not cards.

Each pane draws its own header (`H_PANE_HEADER`) and its own body: the
tab's terminal, or its card with the last screen dimmed behind it, as
`render_pane` does today for the one pane. `render_pane` becomes the drawing
of one pane at a rectangle, and what is per pane today moves into a
`PaneUi` per place: the card's `FocusHandle`, the more button's bounds
(`more_button`), the tab drawn there last frame (`in_pane`, which tells a
tab that came into view to measure itself), and the grid size it measured.

Each tab already has its own `TerminalView`, which measures its own bounds
in `prepare` and has its own `ChildSize`. Nothing about that changes: a
pane's terminal fits its grid to the pane, at once, on every frame, and its
program hears the new size at most every `child_size::GAP` while it keeps
changing and once more when it stops. So the debounce is per pane for free.
Dragging a divider between two panes is two terminals' edges moving; each
of their programs hears about ten sizes a second at most, as for a window
edge drag today.

What changes is `Kennel::grid`, today one size that new tabs start at. It
becomes the size of each place (`PaneUi::grid`, set by
`TerminalEvent::GridChanged` from whichever tab is in that place). A tab
starts at the size of the pane it will appear in, or the focused pane's
when it starts off screen (wake all, waking from the tray), so its program's
first frame is drawn at the right width.

The terminal view stays `cached`, so a frame drawn for a spinner or a hover
in one pane reuses the other terminals' last paint.

### What never resizes a terminal

A layout change resizes terminals once, to their final size, never
frame by frame. Each size is a redraw for claude, and a storm of them
leaves half-drawn copies in the scrollback. So:

- Splitting, closing a pane and dropping a tab snap the terminals to their
  final sizes; what moves is drawn over them (the preview, the focus ring,
  the new pane fading in), as below.
- While the docked sidebar slides, the panes keep their final widths and
  slide along, as the one pane does today.
- While workspaces slide, both sets keep their sizes and only move.

### Tabs that are not on screen

As today, a tab that isn't drawn isn't measured, and hears nothing while it
is out of sight. When it comes into a pane, `came_into_view` makes the next
size count at once, so its program redraws for that pane before you read
it. This is exactly the path a tab switch takes now, per pane.

### Rows in the sidebar

The sidebar has to say which tabs are open, which was half of the ask:

- The focused tab's row looks as the active row does today.
- A tab in another pane gets a quieter fill (the row hover's) and, at its
  right edge, a small map of the layout with its place filled, in
  `text_muted`, the focused place in `accent`. 12 px, `ICON_SM`, drawn with
  the same pieces as the marks in marks.rs.
- A tab on screen always has a row, even in a collapsed folder or while
  sleeping tabs are hidden, the way the active tab always has one now
  (`Kennel::hidden`).

### Focus

One pane has the keys, always, and it is always plain which:

- The focused pane's header reads as the header does today. The others'
  headers dim their name to `text_secondary`; their buttons stay where they
  are.
- A 1 px ring in `accent` sits just inside the focused pane, drawn only
  when there is more than one pane. When focus moves, the ring glides from
  the old pane's rectangle to the new one's on a spring (`OPEN`), a single
  rectangle of four springs that rests as soon as it lands. Under
  `motion::calm` it jumps.
- An unfocused terminal draws its cursor hollow, as an unfocused terminal
  does now, and is told focus out (`report_focus`), so programs that dim
  themselves do.
- Amber still means one thing: a tab waiting on you. A waiting tab in an
  unfocused pane says "Waiting" in its header in the amber of its news,
  never as a ring, so it can't be mistaken for focus.

The one rule for showing a tab, used by a click in the sidebar, the next
and previous tab keys, ctrl+1 to ctrl+9, the quick switcher, the tab that
needs you, a notification's click and `kennel-desktop open`:

1. The tab is in another workspace: switch to it (with the slide), then go on.
2. The tab is in a pane: focus that pane.
3. Otherwise it replaces the tab in the focused pane. The tab it replaces
   goes off screen and keeps running, as a tab you switch away from does
   today.

So the highlighted row is always the tab with the keys, and walking the
sidebar with alt+j walks the panes too where it meets one.

With the mouse: a press anywhere in an unfocused pane focuses it (a capture
handler on the pane, as `clear_selection` is caught today) and goes on to
the terminal, so a drag to select text works from the first press. A plain
click on a link in an unfocused pane only focuses, so glancing at a pane
never opens a browser. The scroll wheel scrolls the pane under the pointer
without moving focus.

### Keys

New entries in keys.rs, each with defaults on every system. These are the
proposal; stage 2 runs keys.rs's own tests for clashes and checks each one
against claude, codex and a shell's line editor before it ships, as
TODO.md asks of new keys.

| id | What it does | Linux | Windows | macOS |
|---|---|---|---|---|
| `split-pane` | Splits the focused pane along its longer side and opens the quick switcher to pick what goes in it; esc takes the new pane away again | `ctrl+shift+\` | `ctrl+shift+\` | `cmd+\` |
| `close-pane` | Takes the focused pane away; its tab keeps running | `alt+shift+w` | `ctrl+f4` | `alt+cmd+w` |
| `focus-pane-left`, `-right`, `-up`, `-down` | Moves the keys to the pane that way | `alt+shift+left` and so on | `ctrl+shift+left` and so on | `alt+cmd+left` and so on |
| `zoom-pane` | Shows only the focused pane until pressed again (this run only) | `alt+shift+f` | `ctrl+f11` | `shift+cmd+enter` |
| `workspaces` | Opens the workspace switcher | `alt+shift+o` | `ctrl+shift+home` | `alt+cmd+o` |
| `next-workspace`, `prev-workspace` | The next or previous workspace | `alt+shift+pagedown`, `alt+shift+pageup` | `ctrl+alt+pagedown`, `ctrl+alt+pageup` | `ctrl+cmd+]`, `ctrl+cmd+[` |

Notes on the choices: on Linux claude and codex take alt+up and alt+down,
not with shift; on Windows kennel stays off alt, and ctrl+shift with an
arrow takes word selection from PowerShell inside a tab (keys.json gives it
back); ctrl+f4 closes a document in Windows' own apps; on the Mac the keys
are cmd based and leave option for typing. Swapping two panes has no key:
drag one onto the other, or use "Swap with" in the pane's menu.

Each goes in the key sheet (help.rs) in a new group, "Panes and
workspaces", and every button, tooltip and toast names its key through
`keys::first` or `{id}` in `keys::fill`.

### The pane's header and menu

Each header has the tab's name, its state, its path, the sleep or wake
button and the more button, as now, plus a close button for the pane
(only while there is more than one) that takes the pane away. The more menu
gains: "Split right", "Split down", "Swap with" (a submenu of the other
panes by tab name), "Show only this pane" (zoom-pane) and "Close pane".

Only the top row of headers is the title bar: they drag the window and hold
the system's window buttons, the leftmost top header the room for the Mac's
lights while the sidebar isn't docked, the rightmost top one the buttons
kennel draws at the end under client decorations. Headers of a lower row
are plain headers.

### Small windows

A pane needs room to be useful: at least 360 design px wide and 200 tall
(the header and about eight rows). When the pane area can't give every
column that width, kennel shows only the focused column, full width, and
the same for the two panes of a column that is too short. Nothing in the
saved layout changes, a small map of the layout in the header shows where
you are, and the focus keys move through the hidden panes as if they were
there. Make the window bigger and the grid comes back. It is the same idea
as the sidebar hiding itself under 720 px.

### A tab in a pane that sleeps, exited or failed

Its pane shows its card, at that pane's size, with its last screen dimmed
behind it (screens.rs), exactly as the one pane does today. Enter wakes it
when that pane is focused; the wake button wakes it from anywhere. Switching
or splitting never wakes a tab, so restoring a workspace with four panes of
sleeping tabs costs nothing.

### What existing features do with several panes

| Feature | With several panes |
|---|---|
| Status marks and the inbox | Unchanged on rows. Each pane's header says its tab's state. A tab that finishes in a pane on screen while the window is in front is not marked unseen and makes no notification: you can see it. A tab that starts waiting in an unfocused pane gets the row's halo and its header's "Waiting", and the notification it gets today as a background tab, since it needs your keys. |
| Sleeping idle tabs | A tab on screen is never slept for being idle, focused or not (`Idle::active` becomes "on screen"), and the tray's sleep idle and alt+shift+z skip it, so a dev server you are watching stays up. Runaway checks follow the same rule. |
| The brake | Unchanged for every tab. `brake::yours`, the tab exempt from the reserve because you are in it, stays the focused tab only: a pane you glance at is not one you are driving, and the brake errs toward keeping your limit. A tab the brake stops shows its card in its pane. |
| Undo | Unchanged. Copies are kept per tab whatever is on screen. The undo key opens the timeline for the focused tab. |
| Who wrote this and `why` | Unchanged. A right click on a path in any pane focuses that pane first and asks about that tab's project. |
| The composer (queue message) | Opens in the focused pane, sized to that pane. |
| Find and keyboard hints | Act on the focused pane's terminal only. |
| New output pill, starting and the held screen | Per pane, each in its own pane's corner. |
| Files dropped from a file manager | Paste into the pane they are dropped on, which takes focus. |
| Onboarding | Lessons about "the tab you are on" mean the focused tab. One new tip, once you have three tabs awake and have never split: "Drag a tab onto the terminal to see two at once". |
| Accessibility | Each pane is a group named "Pane 2 of 3, api" in reading order, focus moves say so, and each divider is a separator you can reach with the keyboard (focus-controls) and move with the arrows. |
| The local API | `kennel-desktop tabs --json` and `events` gain `workspace` (its name), `shown` (on screen) and `pane` (its place) for each tab; `active` stays the focused tab. Programs reading the old fields see what they saw. A layout change is a `Changed` event for the tabs it moved. |
| The tray | Waiting and finished rows as today; picking one shows it by the rule above. |
| The spinner | Runs while any tab on screen spins, as it runs for the one tab today, and holds still while another app is in front. |
| The window title | The focused tab's name, then the workspace's when there is more than one: "api — Client work — kennel". |

## Dragging, with a preview of where it lands

### What can be dragged where

| Dragged | Over | Letting go |
|---|---|---|
| A tab row (or a selection) | The sidebar list | As today: a place among the rows, a folder, the pins |
| A tab row | A pane's middle | Shows it in that pane |
| A tab row | A pane's left or right edge zone | A new column beside that pane's column, holding the tab |
| A tab row | A pane's top or bottom edge zone | That pane's column becomes two stacked panes |
| A tab row | The far left or right strip of the pane area | A new column at that end |
| A selection of two to four tabs | The pane area | "Show side by side": they fill a fresh layout of that many panes, in sidebar order |
| A pane, by its header | Another pane's middle | The two swap |
| A pane, by its header | Another pane's edge zone | It moves there; its old place closes up |
| A pane, by its header | The sidebar | It leaves the split; its tab keeps running and keeps its row |
| Either | A workspace in the switcher strip | Held there for a moment (`SPRING_LOAD`, as for a folded folder) the workspace slides in and the drag goes on there; let go on the strip itself to move the tab there without switching |

A zone that would break a limit (a fourth column, a fifth pane, a third
pane stacked in one column) is not offered: over that part of the pane, the
middle zone (replace) reaches all the way out. With four panes only replace
and swap are left. Dropping where nothing would change draws nothing, as
the drop line does today (`drop_moves`).

The edge zones are the outer third of a pane on each side, with the left
and right ones taking the corners, and a strip of 24 px at the pane area's
far edges. `spaces::drop_at(layout, rects, point, dragged)` returns the
layout after the drop, or none; it is plain logic with tests, so the
preview and the drop can never disagree.

### The preview

While a tab or a pane is held over the pane area, the panes stay where
they are and a preview of the result is drawn over them:

- A scrim (`bg_scrim`) dims the panes as the floating sidebar's does.
- Over it, one card per pane of the layout as it would be after the drop,
  at that pane's final rectangle, inset by `S4`: `bg_elevated`, `R_MD`,
  `border_float`, with the tab's mark and name in the middle. The pane the
  dragged tab would take is ringed in `accent` and filled with
  `accent_soft`, as a file dragged over a pane is today.
- Moving between zones, each card glides from where it was to its new
  rectangle on springs (`OPEN`), keyed by the tab it shows, like the rows'
  FLIP in motion.rs: the cards make room for the new pane the way the
  real panes will, so you see the layout you would get, changing as you
  move.
- Leaving the pane area, or letting go, fades the preview out (`FADE`).
  On a drop the terminals snap to their new sizes underneath, the new pane's
  content fades in (an fx.rs presence) and the focus ring glides to it. The
  preview card and the real pane sit in the same rectangle, so the eye
  reads it as the card turning into the pane.
- Under `motion::calm` the cards jump to their places and nothing fades.

Why a preview over the panes, and not the real terminals moving under the
pointer: every move would resize the programs, which is the redraw storm
above. The cards cost a handful of rectangles, drawn only while a drag
lasts.

### What follows the pointer

The sidebar's drag draws its lifted row itself and tracks the pointer on y
only (`Ghost` renders nothing). Once the pointer leaves the list for the
pane area, the lifted row gives way to a small chip at the pointer, the
tab's mark and name on `bg_elevated` with the popover shadow, and a count
badge for a selection, as the lifted row has. A pane dragged by its header
gets the same chip. The root view follows the pointer for it with
`on_drag_move`, as it does for the sidebar's divider. Back over the list,
the chip gives way to the lifted row and the drop line again.

A pane dragged over the sidebar shows the drop line where its row would
go, and the pane area's preview shows the layout without it.

### Dividers

The hairline between two panes has a 6 px hit area, the resize cursor and
`border_strong` on hover. Dragging it resizes the two sides at once (their
programs hear as above), clamped to the minimum pane size. A double click
makes the panes on that line even. The new shares are saved once you let
go, not on every move.

## Workspaces

### As built in stage 4

Where the build differs from the design below, and what is left:

- The slide draws only the workspace coming in: its rows and panes start
  `SLIDE_SPACE` design px to its side and `SLIDE_SPACE_FROM` visible and
  glide in on one spring (`Fx::space_shift`). The one going out is gone
  in the first frame. Drawing both would draw the old workspace's
  terminals again for a quarter second; left for after the real-screen
  check says the single slide reads as a switch.
- A tab dropped on a workspace's name in the strip moves there without
  switching. Holding it there to slide that workspace in is not built.
- The switcher's rows are reordered with `shift` and an arrow, not by
  dragging, and renamed and deleted with `r` and `delete`, or their
  buttons on hover. Renaming and making one use the project sets' name
  dialog (ui/sets.rs).
- Windows' next and previous workspace are `ctrl+f12` and
  `ctrl+shift+f12`: `ctrl+alt` is AltGr there, which keys.rs refuses.
- The switcher's key is `alt+shift+space` on Linux, `ctrl+shift+f11` on
  Windows and `ctrl+cmd+o` on a Mac. The proposal's keys went to "Notify
  me when it prints" (`alt+shift+o`, `alt+cmd+o`), and a branch for
  opening the editor asks for `ctrl+shift+home`. keys.rs's
  `no_two_actions_share_a_default_key_in_one_context` fails when two
  actions meet on one key.
- The folder functions work on the workspace on screen alone
  (`Kennel::scoped`, `Kennel::here`), so moving a tab at a folder's edge,
  a folder at the top level or a tab between folders never lands among
  another workspace's. New folders and project sets open in the
  workspace on screen.
- The question about an account is asked for a move to another workspace
  ("Move folder" instead) and for a drag or a menu move out of the folder
  in the sidebar ("Move anyway").

### In the sidebar

With only Main there is no new chrome at all: a strip appears once there
are two workspaces.

The strip sits under the sidebar's header: a segmented control of the
workspaces by name (controls.rs, `Slide`, so the selected thumb glides
between them), `H_SEGMENTED` tall. Each segment carries a small amber dot
when a tab in that workspace waits on you, and a muted one when one
finished unseen, so you know another workspace needs you without going
there. With more than four, or names that don't fit, the strip shows the
current one and a chevron that opens the switcher.

The switcher (the `workspaces` key, or a click on the chevron) is a popover
list like the usage popover: each workspace with its counts ("3 awake, 1
waiting"), numbers 1 to 9 to pick one, and "New workspace" at the bottom.
Its rows can be renamed in place (rename's key on a row, or a double click,
as for tabs) and dragged to reorder.

Making one: "New workspace" in the switcher, in the sidebar header's new
menu and in a tab's menu ("Move to new workspace"). It starts empty, with
its name ready to type.

Deleting one: from its menu in the switcher. It asks once, saying what
happens ("Its 4 tabs and 2 folders move to Main. No tab closes."), and moves
them to the first workspace, or the next one when it is the first. The last
workspace can't be deleted.

### Moving tabs between workspaces

From a tab's menu ("Move to workspace", a submenu), by dragging its row
onto the strip, or a folder's menu for the whole folder with its tabs. A
tab moved alone leaves its folder and goes in no folder there. A running tab
keeps running; it only leaves its pane.

A folder's variables can give its tabs their account (`CLAUDE_CONFIG_DIR`,
`CODEX_HOME`). A claude or codex tab moved alone out of a folder whose
variables change its account would resume, next time, under another account
that doesn't have its session. So that move asks first, and offers to move
the whole folder instead. Dragging such a tab out of its folder in the
sidebar has the same gap today; stage 4 gives it the same question, and
TODO.md tracks it.

### Switching, and the slide

Switching is instant to the keys: focus goes to the new workspace's focused
pane in the same frame. What you see slides:

- The sidebar's list and the pane area move together, sideways, the new
  workspace coming in from the right when it is further along the strip and
  from the left when it is before it, the old one going out the other way.
  One spring from 0 to 1, response `OPEN`, critically damped, so a second
  switch midway turns it around without a jump.
- Both workspaces' panes are drawn for those frames, each at its own final
  size, only their origin moving. Nothing resizes and no program hears
  anything. The old workspace's tabs went off screen at the start, as for a
  tab switch; the new ones came into view and measure at once.
- The strip's thumb glides to the new workspace at the same time.
- Under `motion::calm`, it is a cut.

Moving several terminals for about a quarter of a second is the costliest
motion kennel has; stage 4 measures it with scripts/bench.sh (CPU while
sliding between two workspaces of four panes, and at rest after), and it
has to rest as soon as it lands, like every spring here.

### A workspace with no tabs

Its pane area shows the welcome card, worded for it ("Nothing in Client
work yet"), with new tab and open session and "or drag a tab onto this
workspace's name". Its sidebar list is empty but for that line. It keeps
no layout: its first tab opens in one pane.

## Edge cases

- **A tab asleep in a pane** shows its card and last screen at that pane's
  size; nothing wakes it but you. Its pane keeps its place.
- **Closing a tab in a pane** closes the pane, and the layout closes up:
  the other pane of its column takes the column, or the columns either side
  share its width. Focus goes to the pane that took its room. A tab that
  exits keeps its pane and shows its exit card; only closing takes the pane.
- **Closing the last pane** is not possible: with one pane, close-pane does
  nothing and the header has no close button. Closing the only tab of a
  workspace leaves the empty workspace's card.
- **A 4-pane grid in a small window** shows only the focused column, or
  pane, as above, and keeps the grid for when the window grows. Below the
  sidebar's own threshold the sidebar hides first.
- **A workspace with no tabs**, see above.
- **Sleeping tabs hidden** (alt+shift+h): a sleeping tab in a pane keeps its
  row.
- **A tab dragged to the pane it is in** changes nothing and draws no
  preview.
- **The window closed with kennel still running** keeps every workspace
  and layout in memory; the next window shows them as they were.
- **Font size and interface size** change every terminal on screen at
  once; each pane's program hears its new size as after a window resize.
- **A session opened from the picker or the library** opens in the current
  workspace, in the focused pane, unless it already has a tab somewhere.
- **The doorbell** (`kennel-desktop open DIR` to a running kennel) opens in
  the current workspace.
- **Two kennels** (a throwaway state folder beside your own) are separate
  as ever; workspaces live in each one's tabs.json.

## Build stages

Each stage is its own branch off this one, its own commits, and passes the
checks from desktop/ before it merges: `cargo fmt --all`,
`cargo clippy --workspace --all-targets --features kennel-desktop/mac-test
-- -D warnings`, `cargo test -p kennel` and
`cargo test -p kennel-desktop --features mac-test`, plus the Windows and
macOS scripts and the TUI where they can run. Each stage that adds something
you can see adds its line to CHANGELOG.md under `## 0.1.0 - 2026-10-23`,
and its keys to help.rs, in the commit that makes it, as AGENTS.md asks.

1. **Data model, migration and tests.** src/spaces.rs (`Space`, `Column`,
   the layout's pure operations: places, split, close up, swap, move, drop
   zones, `drop_at`), the new fields in src/state.rs and src/folders.rs,
   tidying in `parse`, saving that writes nothing new for one workspace and
   one pane, `Kennel` holding the workspaces and the current one with
   `on_screen(index)`, the TUI passing the fields through, closed.json, and
   every test in "Stage 1 tests". Nothing visible changes.
2. **Split view: drawing, sizing, focus and keys.** ui/panes.rs, `PaneUi`,
   `render_pane` per place, dividers, the focus ring, the rule for showing a
   tab, the sidebar's on-screen rows, the pane header and menu, small
   windows, the keys above, and the table of existing features (idle sleep,
   unseen, spinner, held screens, composer, hints, find, a11y, the API's
   fields). `KENNEL_DEMO` steps `split=right`, `layout=grid`,
   `pane-focus=N` and `zoom-pane` for screenshots of each layout in a dark
   and a light theme.
3. **Drag with live previews.** Drop zones on panes and the pane area's
   edges, the preview cards and their springs, the chip that follows the
   pointer, dragging a pane by its header (swap, move, out to the sidebar),
   showing a selection side by side, the onboarding tip. Demo steps
   `drag-tab=NAME`, `drag-pane=N`, `over=X,Y` (held like `HOLD_DRAG`) and
   `KENNEL_SLOW=10` screenshots caught halfway.
4. **Workspaces: the strip, the switcher and the slide.** Making, renaming,
   reordering and deleting, moving tabs and folders, the question for a move
   that changes a tab's account, the waiting dots, the switcher, the keys,
   the needs-you key, the quick switcher, notifications and the doorbell
   across workspaces, the slide and its CPU numbers. Demo steps
   `workspace=NAME`, `workspaces` and `new-workspace`.
5. **Docs.** README.md and desktop/README.md (what split view and workspaces
   do, the keys per system), help.rs checked against keys.rs, CHANGELOG.md
   read through as a whole, PRIVACY.md (tabs.json now holds workspace names
   and each workspace's layout; nothing new is read), TODO.md (move "Two tabs
   side by side" out of "Not decided yet" to done, and the real-screen
   checks below), and "What kennel is not" in TODO.md and the positioning
   notes changed from "no splits" to "simple splits (up to 4), not a
   multiplexer". Everything said only once it is built and tested.

### Checks that need a real screen

These go in TODO.md in stage 5, since no headless screenshot can settle
them:

- The feel of the drag preview and the workspace slide on a Mac, a Windows
  PC and a GNOME session, at 60 Hz and on a high refresh screen.
- CPU at rest with four panes of idle claude tabs, and while sliding.
- claude's screen and scrollback after a divider drag, a split and a close.
- The pane keys inside claude, codex and a shell on each system.
- The title bar: window dragging, double click to maximize, the Mac's lights
  and Windows' snap layouts with two rows of panes.
- A screen reader reading pane names and focus moves on each system.
