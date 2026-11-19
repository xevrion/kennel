# The mini window

Status: designed on 2026-11-18 and built on branch `feature-mini-window`
the same day. Unit tested and drawn in GPUI's headless test windows; not
yet tried on a real screen on any system. TODO.md lists what to try, under
"The mini window" in Done.

A small window that stays above other apps (on Linux once the desktop is
told to keep it there) and lists the tabs that matter right now, so you can work in an editor or a browser and still see when an
agent waits on you. A click on a row brings kennel up on that tab.

## What it lists

Three groups, in this order, across every workspace:

1. **Waiting on you**, longest wait first (the order `alt+u` visits). The
   second line says what the agent asks, in the same words as the sidebar
   row (`Tab::asked`, from turns.rs), else "Waiting on you".
2. **Working**, in sidebar order, with the same stepped spinner as the
   sidebar.
3. **Finished**, the tabs that finished while you looked elsewhere and
   that you have not opened since (`Tab::unseen`), oldest first.

Snoozed tabs are left out of the first and third groups, as `alt+u` and
the tray leave them out. Each row has the tab's status mark, its name, and
on its second line what it asks or does. Its right end shows the tab's
share of its account's 5-hour window once that is worth showing ("~42%"),
or "Braked", exactly as the sidebar row does (`share_row_mark`). A tab on
another account than kennel's own names the account, and with more than
one workspace each row names its workspace, so "api" in Work and "api" in
Home read apart.

With nothing in any group the window says "All quiet" and how many tabs
are awake. It does not hide itself. A window that comes and goes would
take the keys on Linux every time it came back (no Linux backend in GPUI
honors "don't focus"), and would jump in and out of the corner of your eye,
which is what the window is meant to stop.

## Keys to answer a wait

None. `ui/answer.rs` copies the last answer; there is no code in kennel that
answers a question in a tab, and typing "y" into a terminal from a window
that does not show the question could approve something that changed since
you read it. A click opens the tab, where you see the question and answer
it with the agent's own keys.

## A second window, not the main one shrunk

A second GPUI window of its own. Shrinking the main window would hide the
terminals, fight the saved size and place (placement.rs) and full screen,
and lose the window's own place on a Mac's Spaces. A second window keeps
the main one exactly as it was, open or closed, and needs nothing GPUI
lacks:

- **macOS**: `WindowKind::PopUp`, which GPUI makes a non-activating
  `NSPanel` at the pop-up level that joins every Space and shows over full
  screen apps (`CanJoinAllSpaces`, `FullScreenAuxiliary`). An `NSPanel`
  hides whenever its app is not in front, so `platform::window::keep_up`
  sets `hidesOnDeactivate` to NO; without it the window would vanish just
  when you switched away. GPUI's panel can also become the key window, so
  a click, a drag on the header or the x would take the keys from the app
  you are typing in and lose them, since the mini window handles none;
  `keep_up` sets `becomesKeyOnlyIfNeeded` to YES, and as GPUI's view never
  asks for the keys (`needsPanelToBecomeKey`), the panel never becomes
  key. Clicks reach it without kennel coming to the front or the keys
  moving (`acceptsFirstMouse`); a click on a row then brings kennel up
  with `cx.activate(true)`, and the keys go to that tab even when it was
  the one already shown. GPUI calls `on_reopen`
  (a click on kennel in the Dock) only when AppKit says no window is
  visible, and the panel is; `platform::window::reopen_always` swaps
  GPUI's `applicationShouldHandleReopen:hasVisibleWindows:` for one that
  always tells GPUI "none", so the Dock brings the main window back with
  the mini window up.
- **Windows**: `WindowKind::PopUp`, which GPUI makes a `WS_EX_TOPMOST`
  tool window: above other windows, no taskbar button, shown without
  taking the keys (`SW_SHOWNOACTIVATE`). GPUI answers every click on an
  inactive window with `MA_ACTIVATE`, so `keep_up` puts kennel's own
  window procedure in front of GPUI's that answers `WM_MOUSEACTIVATE`
  with `MA_NOACTIVATE`, and adds `WS_EX_NOACTIVATE`, which keeps a drag by
  the header (`WindowControlArea::Drag`, a caption to Windows) from
  activating it. It asks for no title bar options: with them GPUI keeps
  the caption Windows gives a window of GPUI's pop-up style (0, an
  overlapped one). `keep_up` also turns that style into `WS_POPUP`, so the
  client area is the whole window and its height is what `mini_height`
  counts.
- **Linux**: an ordinary window. On X11 GPUI's pop-up is override-redirect,
  which no window manager can move, so its place could never be yours, and
  Wayland has no way for an app to stay on top at all. The window is
  titled "kennel mini" so a window rule can float it and keep it on top
  (GNOME and KDE also have "Always on top" in the window's menu); the
  README says how. It asks for client decorations, so it draws the same
  header on X11 and Wayland (a compositor that refuses adds its own frame),
  and a right click on that header opens the desktop's window menu, where
  GNOME and KDE keep "Always on top". It takes the keys when it opens, as
  any new window does there, and never again: it does not come and go by
  itself. Opened from the main window (its key or the settings switch, when
  that window had the keys), kennel asks for the keys back for the main
  window, and at start it always does, since no X11 or Wayland window is
  active yet then. The check waits until GPUI is done with the key press:
  while the main window is handling it, `is_active` can't look at that
  window and says None (`open_keeping_keys`). X11 grants the request.
  GPUI's Wayland `activate` sends an activation token it says is likely
  rejected (KWin and Mutter may only mark kennel's window as asking for
  attention), so on Wayland the keys probably stay with the mini window.
  Opened from the tray while another app is in front, it keeps them too.
  So it has a key context of its own (`Mini`) where the same key hides it
  again.

## Toggling it

- A key, `mini-window` in keys.rs: `alt+shift+m` on Linux, `ctrl+shift+f9`
  on Windows, `ctrl+cmd+m` on a Mac.
- The tray: "Show mini window" or "Hide mini window".
- On a Mac, View › Show or hide mini window.
- "Show the mini window" in Settings › Background, a switch that says
  whether it is up now.
- The window's own close button.

The key and the menu item run `ToggleMini`, handled for the whole app
(`cx.on_action`), so the menu works while the main window is closed.

## What is saved

`desktop.json` gets four optional fields: `mini` (on or off), and
`mini_x`, `mini_y` and `mini_display` for its place, as for the main
window. A file without them opens with the mini window off; an older
kennel ignores them. A move is saved once the window has held still for a
second, as for the main window.

## Edge cases

- **Several displays**: it opens where it was when its display is still
  there and enough of it would be on screen to grab, else at the top right
  of the main display (placement.rs, `mini_pick`, the same rule as the
  main window's). X11's one screen spanning every monitor gets the top left,
  which is on a monitor.
- **Full screen apps on a Mac**: shown over them, as above.
- **Wayland**: the compositor picks the place and the stacking. The saved
  place is kept for X11 and the other systems.
- **The main window closed**: the mini window stays while kennel keeps
  running. A click on a row opens the main window again on that tab. When
  closing the main window quits kennel, the mini window goes with it: the
  check that quits once the last window closes leaves the mini window out
  of the count.
- **Theme**: it draws with the same tokens and follows a change at once,
  also when the system goes dark while the main window is closed.
- **Reduced motion**: the spinner holds still (a working dot, as for a
  session running elsewhere) when the system asks for less motion or the
  window is drawn on the CPU (`motion::calm`).
- **At rest**: it redraws only when what it lists changes. The model is
  rebuilt when the workspace changes and compared with the last one, as the
  tray's is; the spinner steps only while a listed tab works.
- **Interface size**: its sizes come from style.rs, so it grows with the
  rest, and a change of interface size resizes the open window to match
  (`Workspace::fit_mini`); more rows than fit scroll.

## Tests

- The model: which tabs land in which group and in what order, snoozed
  tabs left out, the question's words, the workspace tag only with more
  than one workspace, the account only when it is not kennel's own.
- The place: saved place kept, a display unplugged, a place off screen,
  X11's spanning screen, no display at all.
- The tray's entries with the new item, in both states.
- desktop.json: an older file loads with it off; the fields round-trip.
- The key: it has defaults on every system and no clash (keys.rs's own
  tests cover every entry).
- A headless GPUI window draws the view, and a click on a row picks its tab.
- Its key, as keys.rs binds it, reaches the app while the mini window has
  the keys.
- Its key pressed in a stand-in main window that has the keys: a second
  window that takes them, as a Linux window manager would give them, hands
  them back; this fails when the check runs inside the key's handler.
  Opened while the main window is behind, nothing takes them back. Opening
  at start has no test of its own: it needs a whole workspace, and it asks
  for the keys back without any check.
- The settings switch is under Background, found by "always on top", and
  names its key.
- On a Mac, `keep_up`'s panel settings: a stand-in panel is told
  `hidesOnDeactivate` NO and `becomesKeyOnlyIfNeeded` YES, and AppKit's
  NSPanel answers both. Whether the keys really stay put needs a Mac's
  screen (TODO.md).
