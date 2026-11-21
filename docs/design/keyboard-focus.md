# Keyboard focus in dialogs, sheets and settings

Status: built on `feature-keyboard-focus` (TODO.md, Done, says what was
tested and what still needs a real screen). Most of the parts existed
before (the keyboard pass, e15e065d, and the confirm's own keys, 7e4d1fa0).
What this settles is how the keys that dialogs bind for themselves and
GPUI's tab stops fit together, which TODO.md left open under UI.md C6.

## What there is today

- **Controls are tab stops.** `controls::keyable` makes a button, switch,
  segment, chip, stepper or badge focusable, a tab stop, in the `Control`
  key context, with a role, an `aria_label` and a `focus_visible` ring.
  A mouse press calls `prevent_default`, so a click never takes the keys.
- **Four bindings for `tab`**, picked by the deepest key context:
  - `Control`: `NextControl` / `PrevControl` (`ui/keyboard.rs`), which
    call `tab_within`.
  - `Overlay` (a dialog's field has the keys): `Complete` / `Back`
    (`ui/commands.rs`). `Complete` toggles "search inside" in the picker
    and the library, completes the folder in the new tab dialog, walks the
    page in settings, and calls `tab_within` everywhere else. `Back` calls
    `tab_within(false)` everywhere, or walks back in settings.
  - `Confirm`: `Next` / `Prev`, which move `yes_focused`, a focus the
    dialog keeps itself. Its two buttons are `tab_stop(false)`.
  - `Kennel` (`focus-controls`, `ctrl+f6`): from the terminal to the
    window's controls and back.
- **`tab_within`** steps GPUI's window-wide tab order until it lands inside
  the open overlay's root (`overlay_root`), wrapping at the ends.
- **Where the keys start** is `overlay_home`. **Where they go back** is
  `remember_keys` / `give_keys_back`, kept when the first overlay opens.
- **Settings** has two composite stops, the theme cards and the list of
  keys (`cards_stop`, `keys_stop`): the arrow keys move inside them, tab
  goes on.
- **A held question** (`Confirm::FromTab`, `kennel-desktop quit`) takes no
  yes and no move of `yes_focused` for `HOLD` after it is drawn and after
  every key or click (`ConfirmDialog::settled`).

This already works. What is wrong with it:

1. The order of precedence lives in four handlers, so it is easy to break
   one surface by fixing another, and nobody can say in one place what
   `tab` does.
2. In the new tab dialog, `tab` in the branch or task field goes back to
   the folder field instead of on, so those fields trap the forward key.
3. GPUI orders a window's stops by paint order. The overlay is painted
   last, so its stops come after every sidebar and pane button, and
   `tab_within` walks past all of them on every press. It works, but
   nothing says the dialog's stops are in reading order or contiguous.
4. Esc from a dialog opened from another one (an agent form from Settings
   › Agents) goes back to the first dialog, but the keys land on its
   search field, not the button you pressed.
5. Fields carry no name of their own (a reader hears the placeholder or
   nothing), the dialog surface has no role or name, and the rows of the
   lists in dialogs have no list roles.
6. The confirm draws its ring whether or not the keyboard is in use.

## The model

### One rule for tab

`tab` and `shift+tab` go to the next and previous control of the surface
the keys are in, in reading order, wrapping at its ends. They never leave
the surface while it is open. A surface is an open dialog, sheet, popover,
menu or the image viewer; with none open, it is the window (reached by
`focus-controls`).

Three exceptions, checked in this order, innermost first. Nothing else may
take `tab`:

1. **A held question takes it and does nothing.** While a question asked
   from outside is held, `tab`, `shift+tab`, `left` and `right` move
   nothing, as now. They still count as input that restarts the hold.
2. **A field that completes takes the forward `tab`.** Only the new tab
   dialog's folder field (shell-style completion) and the picker's and the
   library's search fields ("search inside") claim it, because `tab` is
   their documented key, in their hints and in the key sheet, and changing
   it breaks what people use (AGENTS.md, "Removing or renaming things").
   `shift+tab` from them always moves back, so every control is still
   reached: back from the field lands on the surface's last control and
   goes on from there. No other field claims `tab`. The new tab dialog's
   branch and task fields move on in reading order.
3. **A composite stop takes the arrows, not tab.** The theme cards, the
   list of keys, and every list in a dialog (sessions, folders, menu items,
   workspaces, accounts, timeline copies, inbox rows) are one stop each or
   none. The arrows move inside them; `tab` goes on to the next control.
   Rows are never stops, so `tab` never walks a list. The terminal font's
   pop-up button in settings is one stop; while its list is open the
   arrows walk the list, `enter` or `space` uses the lit line, and `esc`
   or `tab` closes it, `tab` going on to the next control. Pressed with
   the pointer, the button gives the keys to the settings pane, so a field
   that had them doesn't take the arrows for its caret.

The confirm is a surface with two controls whose focus it keeps itself
(below), so in it `tab` and `right` go to the answer drawn last and
`shift+tab` and `left` to the one drawn first, under rule 1.

### One function for it

All the `tab` handlers call one function:

```rust
// ui/keyboard.rs
pub(super) fn tab_key(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Workspace>)
```

It applies the exceptions above in order, then `tab_within(forward)`. The
bindings in `actions.rs` stay as they are, so the keymap tests and keys.json
are untouched: `Complete`, `Back`, `NextControl`, `PrevControl` and the
confirm's `tab` bindings all route through `tab_key`. The confirm keeps
`left` and `right` on `Prev` / `Next`, since in a menu they open and close
"move to". Each surface answers one question for it:

```rust
enum TabClaim { None, Held, Completes }
fn tab_claim(&self, forward: bool, window: &Window, cx: &App) -> TabClaim
```

so the list of who may take `tab` is one `match`, with a test per arm.

### Reading order

The modal surface (`overlay.rs`, `modal`) and a popover's root get
`.tab_group()`. GPUI orders stops in a group by `tab_index`, then by paint
order, and keeps a group's stops together, so the dialog's stops are
contiguous and `tab_within` stops on the first step. Paint order is reading
order (top to bottom, then left to right in a row) everywhere kennel draws
today, including `dialog_footer` on Windows, where the main button is drawn
first and so is first in the order too. A surface that paints out of
reading order (a deferred popover inside a dialog, an absolute badge) sets
`tab_index` in its group rather than reordering its drawing. `tab_within`
keeps its loop as the fallback, since the group only makes it shorter.

Settings is the same rule over a long page: filter, then each section's
controls top to bottom, the cards and keys list as one stop each where they
sit. Reaching a stop off screen scrolls it into view (`scroll_to_item` on
the section), which settings does for the cards already and every control
on the page will do.

### Where the keys start

| Surface | Starts on |
| --- | --- |
| A dialog with a field (new tab, picker, library, switcher, forms, who wrote this, key sheet) | the field (`overlay_home`), the brief when handing a session on |
| Settings | the filter; with `open_settings_at`, the section's first control |
| A dialog with no field (inbox, timeline, pick up, workspaces, accounts) | the surface, with its list's selection on the first row; the first `tab` goes to the first control |
| A menu or popover | the surface, with the first item selected |
| Your own confirm | the answer you asked for (close, quit) |
| A question from outside | the answer that changes nothing (`asked`) |

Opening shows no ring until a key is pressed in the surface, because
`focus_visible` follows GPUI's last input: a dialog opened with the mouse
stays ringless, one opened with a key shows the ring at once on a control.

### Where they go back

Closing gives the keys back to what had them before the surface opened, if
it is still there and on the same tab (`give_keys_back`, as now): the
terminal, its find bar, the button that opened the surface. A surface that
switched tabs leaves them where `focus_active` puts them.

A surface opened from another one remembers its opener the same way: when
the agent form or the environment form closes back into Settings, or a
confirm closes back into the dialog that asked it, the keys go to the
control that opened it, then to that surface's home if the control is gone.
This is a second `return_to` kept on the child overlay (`opened_from`), not
a general stack, since no surface opens more than one level deep.

When what had the keys disappears while the surface is open (a stepper at
its end, a toast's button timing out), `keys_lost` puts them on the
surface's home, as now.

### The ring

Only keyboard focus draws the ring, and only in the window that has the
keys: every control gets it through `keyable`'s `focus_visible`, on
`Tokens::focus_ring`, 2 px with a 2 px gap on filled buttons, tested for
contrast on every theme (`theme.rs`). Each window's root view says whether
it is the key window as it renders (`controls::set_key_window`), and behind
another app `keyable` leaves `focus_visible` out, so the keys keep their
place but nothing shows it, as the system's own windows do; back in front,
the ring is there again. A field shows its own focus (the caret and its lit
edge) for the mouse too, as text fields do everywhere, but also only in the
key window (the caret already hides behind another app). A composite stop draws its cursor (the card or key
row under it) only while it has the keys, and the cursor is set only by a
key.

The confirm is the one place with a mark outside `focus_visible`: `enter`
answers it whichever way it opened, so the answer `enter` gives must be
shown before a key is pressed. That mark moves from the ring to the
button's own face: the default answer is drawn as the strong button
(`Kind::Danger` or `Primary`), the other as `Ghost`, and the ring shows on
the focused one only after a key. When the focus moves to the other
answer, the faces swap with it, so the strong face is always what `enter`
presses. Its buttons stay `tab_stop(false)`: two real stops would show two
rings and let GPUI's `enter` press the one that is not marked, and the hold
has to gate every move, which a GPUI focus change cannot.

### enter, space and esc

- **enter** and **space** on a control press it (GPUI's own press; the
  `Control` context binds them to `NoAction` so nothing above takes them).
- **enter** in a field submits the dialog (`Submit`), except where the
  field makes lines (the environment form, the composer).
- **esc** goes one step out each press: it clears a field that has text in
  the picker and the key sheet, closes a list open inside a dialog ("More
  agents", the folder list), then closes the surface. On a control in the
  window it gives the keys back to the terminal. On a question from outside,
  esc closes it without a yes, held or not, since closing changes nothing.

### The held question

Kept as it is, and now stated as rule 1:

- No `y` key ever answers a question from outside.
- For `HOLD` after it is drawn and after every key or click, nothing
  answers yes and nothing moves its focus: `tab`, `shift+tab`, `left`,
  `right`. They restart the hold like any key.
- It starts on the answer that changes nothing. `enter` gives the answer
  focused, so a stray `tab` then `enter` typed into a shell can at most
  say no.
- `tab_key` asks `ConfirmDialog::settled` first, before any other rule, so
  no later change to the tab order can reach a held question.

### Names for screen readers

Every control has a role and a name, given where it is made:

- **Controls**: `keyable` already takes both; the name is the visible
  label, or the tooltip's words for an icon button.
- **Fields**: `bare_input` and every `Input` take an `aria_label` naming
  what goes in it ("Folder", "Search sessions", "Filter settings"), not
  its placeholder, which changes with the mode.
- **Surfaces**: the modal surface gets `Role::Dialog` (a confirm,
  `Role::AlertDialog`) and the dialog's title as its name; a menu
  `Role::Menu`, its items `Role::MenuItem`.
- **Lists**: `Role::ListBox` on the list, `Role::Option` with
  `aria_selected` and `aria_active_descendant` on the selected row, so a
  reader follows the arrows while the keys stay on the field. The theme
  cards and the list of keys do the same, and so does the confirm on its
  focused answer.
- **Settings rows**: the row is a `Role::Group` named by its label (as
  `settings.rs` does for some already), so a switch reads as "Show
  tips, switch, on".

## What it costs

Nothing at rest: focus and the ring change only on a key, and the a11y
work runs only when a reader is connected (`is_a11y_active`). No new key,
no new setting, nothing stored.

## Building it

In this order, each step a commit with its tests:

1. `tab_key` and `TabClaim` in `ui/keyboard.rs`; route `Complete`, `Back`,
   `NextControl`, `PrevControl` and the confirm's tab through it. No
   behavior change except the new tab dialog's branch and task fields,
   which now move on.
2. `.tab_group()` on the modal surface and popovers; `tab_index` only where
   a surface paints out of order. Scroll the settings page to the focused
   stop.
3. `opened_from` for overlays opened from overlays.
4. The confirm's default answer by face, the ring by `focus_visible`.
5. Names: fields, surfaces, lists, settings rows.
6. README's keyboard paragraph, the key sheet's line for `tab`, and a line
   under "Unreleased" for each change people see (2, 3, 4).

## Tests

Headless, with gpui's `TestApp` (as `confirm.rs` does), no real screen:

- **Order**: a dialog built from `controls` (a field, a switch, a segment,
  three buttons) with window buttons behind it: `tab` from the field visits
  the controls in reading order and wraps; no press ever focuses a stop
  behind it; `shift+tab` does the same in reverse.
- **Claims**: one test per `TabClaim` arm: the folder field completes, the
  picker's field toggles, `shift+tab` from both moves back, the branch
  field moves on.
- **Held question**: `tab`, `shift+tab`, `left` and `right` during `HOLD`
  leave `focus_is_yes` as it was and restart the hold; after `HOLD` they
  move it; `enter` after `tab` during the hold answers no.
- **Return**: close a dialog opened from a button, the keys are on the
  button; close the agent form, the keys are on the Settings control that
  opened it; close one that switched tabs, the keys are on the new tab's
  terminal.
- **Pop-up**: the terminal font's button opens its list with `space`;
  `esc` closes only the list, `enter` uses the lit line, `tab` closes it
  and moves on; opened by the pointer, `up` and `down` stay on the list;
  a filter that hides the button closes the list with it.
- **Ring**: a control focused after a click has no ring style; after a key
  it has, and loses it while another window has the keys, keeping its
  place. The confirm's strong face is on the answer `enter` gives, in both
  orders (`PRIMARY_FIRST` true and false).
- **Names**: draw each surface (the demo steps already reach them) and read
  `window.debug_a11y_tree_json()`: every node with a click or focus action
  has a role and a non-empty name. If the test window builds no tree, the
  test turns accessibility on first; that is the first thing step 5 checks.
- The keymap tests in `actions.rs` stay, unchanged.

Still to be done by hand, since none of it can be seen from here: the whole
pass with a keyboard only on Linux, macOS and Windows, and VoiceOver, Orca
and Narrator on the dialogs and settings.
