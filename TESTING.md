# Testing kennel on Windows and macOS

Thanks for helping. kennel is a desktop app that keeps every Claude Code and Codex session in
one window: a sidebar of tabs that come back after a restart and resume their exact session.
The basics have run on a Mac and on a Windows PC. Undo, who wrote a line and the brake have
been used by hand on Linux only so far (their automated tests also run on macOS), so those
checks matter most.

**What to send back:** for each numbered check, "works", or what happened instead. A
screenshot or a short screen recording is the most useful thing you can send. Also say which
system you're on (for example Windows 11 24H2, or macOS 15 on an M2).

kennel keeps only its own files (the folder is named at the end of each part). It never writes
to your `.claude` or `.codex` folders, never reads your login, and sends nothing anywhere. The
agents in its tabs talk to their own servers, as they do in any terminal.

## Windows

**Get it:** unzip `kennel-w5.zip` anywhere and double-click **`run.bat`**, not the
`.exe`: run.bat puts the shaders where the app looks for them. If you tried the first round
(`kennel-w3-full.zip`), quit that kennel first; your tabs and settings carry over.

Windows may say "Windows protected your PC", because this test build isn't signed. Click
**More info**, then **Run anyway**.

New in this round: tabs run on kennel's own copy of the Windows console host (`conpty.dll` and
the `x64` folder beside the exe, from Microsoft's open source terminal), not the one Windows
ships, to see whether that brings back the status dots and notifications. If tabs don't start
or look broken, quit kennel, rename `conpty.dll` to `conpty.dll.off`, start it again and tell
us whether that fixed it.

You need `claude` (Claude Code) installed for the claude checks, and `codex` for the codex
one. Shell tabs work without either.

**Keys:** new in this round, kennel's keys on Windows stay off `alt`, which graphics
overlays and assistant apps take for the whole system. They are `ctrl+shift` and a letter
instead: `ctrl+shift+n` new tab, `ctrl+shift+p` open a session, `ctrl+shift+a` session
library, `ctrl+shift+y` the tab waiting on you, `ctrl+shift+x` sleep idle tabs,
`ctrl+shift+u` plan usage, `ctrl+shift+j` who wrote a line, `ctrl+shift+backspace` undo, `f2` rename a tab, `ctrl+,`
settings, `f1` every key, `ctrl+shift+q` quit. Copy and paste in a terminal are
`ctrl+shift+c` and `ctrl+shift+v`. `f1` shows the rest.

Then go through the checks below. kennel's own files are in `%LOCALAPPDATA%\kennel`; delete
that folder to start fresh.

## macOS

**Get it:** you build it on your Mac, with one command. It takes about 5 to 10 minutes the
first time.

1. Install Apple's command line tools, if you don't have them: `xcode-select --install`.
2. Install Rust, if you don't have it:
   `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`, then open a new terminal.
3. Get the code (you'll get access to the repository, or a `.tar.gz` of it) and build:

   ```sh
   git clone https://github.com/xevrion/kennel
   cd kennel
   desktop/packaging/macos/build.sh --open
   ```

That makes `dist/macos/kennel.app` and opens it. You can drag it into Applications. To try a
newer version later: `git pull`, then the same build line.

You need `claude` for the claude checks and `codex` for the codex one. kennel finds them on
the `PATH` your login shell sets up, even when opened from Finder or the Dock.

**Keys:** `cmd+t` new tab, `cmd+o` open a session, `shift+cmd+o` session library, `cmd+u`
the tab waiting on you, `alt+shift+cmd+s` (option) sleep idle tabs, `cmd+l` plan usage,
`cmd+y` who wrote a line, `shift+cmd+u` undo, `cmd+,` settings, `cmd+/` every key, `cmd+q` quit.

kennel's own files are in `~/Library/Application Support/kennel`; delete that folder to start
fresh.

## The checks

**The basics**
1. The window opens and draws: sidebar, text, icons, color emoji.
2. A new tab with a shell (new-tab key, pick a shell). Does it start, and can you type and run
   `dir` (Windows) or `ls` (Mac)?
3. A claude tab. Does it start? Does the dot next to its name change between working
   (spinner) and waiting on you (amber ring)?
4. A codex tab, if you have codex. If you have other agent CLIs installed (opencode, gemini,
   grok, cursor's `agent`, copilot, kimi, amp and so on), the new tab dialog should list them by
   itself, with a line under the choice saying what waking that tab does. Open one: does it start?
5. Open a session: it lists your Claude and Codex sessions from this computer. Open an old
   one: it should resume that exact conversation.
6. The session library: your sessions by project and by day, with what each one did.

**Closing and coming back**
7. Close the window while a claude tab is working. kennel should keep running (Windows: an
   icon in the tray at the bottom right, maybe under the ^ arrow; Mac: an icon in the menu
   bar, and in the Dock), and the agent keeps going. Click the icon: the window comes back.
8. Open kennel again while it's already running: the running window should come to the front,
   not a second kennel.
9. Quit kennel (from the tray or menu bar, or the quit key), then open it again: every tab
   comes back asleep, and the one you were on resumes its session.

**Notifications**
10. While you're in another app, let a claude tab finish or ask you something. A notification
    should say which tab. Click it: kennel comes to the front on that tab. (On a Mac it may
    first ask whether kennel can send notifications.) On Windows this didn't work in the first
    round; say whether it does now, and whether check 3's dot changes.
11. The tray or menu bar menu lists the tabs waiting on you, new tab, sleep idle tabs and quit.

**Memory and sleep**
12. Each awake tab shows its memory in the sidebar. Do the numbers look sane (a claude tab is
    often several hundred MB)? Settings › About › Footprint lists the same tabs with the same
    memory, kennel's own memory and CPU (the CPU after about 5 seconds) and how long it took to
    start. Are they close to what Task Manager or Activity Monitor says? Click "Copy as
    Markdown" and paste it anywhere: a table, with each tab named by its program.
13. Sleep idle tabs: it says how much memory it freed, and the tabs show a hollow ring. Press
    enter in a sleeping tab: it wakes into the same session.
14. Close a tab, or put it to sleep: nothing it started should stay behind (Task Manager or
    Activity Monitor).

**Everything else**
15. Plan limits: shows your Claude and Codex limits, once a claude tab has answered once.
    Does claude's own bottom bar still look as it normally does?
16. Typing in a claude tab: no lag, no stuck keys. Paste a long text. Try the emoji picker
    (Windows `win+.`, Mac `ctrl+cmd+space`).
17. Drag a file from Explorer or Finder onto a tab: its path is pasted, in quotes.
18. Settings: change the theme. The whole window follows it (on Windows the title bar too).
    The first theme, "kennel", is the default: graphite with amber for the tab waiting on you.
    The interface is in the system's own font (SF Pro on a Mac, Segoe UI on Windows), with
    only the "kennel" in the sidebar's header in kennel's own (Funnel Sans): does it look
    sharp at 12 px, with medium names for the open tab, and do the icons' thinner lines read?

**New since the first round**
19. The words: menus, settings, dialogs and notifications are in sentence case ("New tab…",
    "Keep agents running when the window is closed"), and "kennel" is always lowercase. Note
    anything that still has a Capital On Every Word.
20. Change a key: Settings › Keys. Pick an action, press a new key: it works at once. Give it
    a key another action has: kennel says so and offers to swap. Reset one, then all. Quit and
    reopen: your keys are still there.
21. Several tabs at once: `ctrl+click` two tabs in the sidebar, then `shift+click` a third
    further down. Right-click one of them: the menu sleeps, wakes, closes or moves all of them
    to a folder. Drag them together to another place.
22. Interface size: Settings, or `ctrl+shift+.` and `ctrl+shift+,` on Windows (`ctrl+cmd+=`
    and `ctrl+cmd+-` on a Mac). Everything gets bigger or smaller, from 80% to 150%. At 150%,
    open the new tab dialog: can you still see its Open button?
23. The new tab dialog: one row of claude, codex, shell and one more agent. If you have other
    agent CLIs, "More agents (N)" (`ctrl+m`, or `shift+cmd+m` on a Mac) opens a list you can
    type into to filter. Pick one: it takes the fourth place, and is still there the next time.
24. Plan usage at the foot of the sidebar: "5h" and "Week" with thin bars, for the open
    tab's account, once a claude tab has answered once. Hover it for when each resets; click
    it for the full list, where each tab shows its share of the 5-hour window. Do the numbers
    match what claude itself shows for your plan?
25. The brake (only if you don't mind spending a little of your plan): in a claude tab's menu
    (right-click it in the sidebar), "Set a brake", then the lowest share. Give that tab a long
    task. When its share of the 5-hour window reaches the brake, kennel presses esc in it, then
    puts it to sleep, and the inbox says so. Press enter on it: it wakes into the same
    conversation. If nothing happens, say what the meter showed. If you can, also turn on
    "Stop a tab stuck in a loop" in Settings › Background and ask a background claude tab to
    run a command that fails, again and again without changing anything, ten times: it should
    stop after the eighth, and never while it fixes something between the tries or while it
    waits on something with `sleep` between them.
26. Who wrote this? (`ctrl+shift+j`, `cmd+y` on a Mac, or right-click a file path a claude tab
    printed): pick a file claude edited in a session. Its lines are grouped by the session that
    wrote them, with what you had asked. Pick one and press enter: that session opens in a tab
    with "Why did you write …?" typed in, not sent.
27. kennel black: Settings › Appearance, the second theme. The window, sidebar and terminal are
    true black.
28. Copy from a claude tab (select, then `ctrl+shift+c`) and paste into Notepad or TextEdit: no
    spaces at the ends of lines, and none of the indentation claude adds on the left.
29. Scroll up in a claude tab while it is writing a long answer: the view stays where you
    scrolled, and doesn't jump to the top or the bottom.
30. With two or three claude tabs awake and the open one busy writing an answer, drag the
    window's edge around for a few seconds. The open tab's text should follow smoothly, and
    claude should keep up during the drag and redraw cleanly when you stop, without leaving
    copies of its screen in the scrollback. Then switch to another claude tab: it should
    already fit the window.

**Undo** (only in a throwaway folder, never in real work)
First run `kennel-desktop drill` in a terminal and paste what it prints into a "Drill report"
issue: it tries undo and the brake on a throwaway project in kennel's own state folder, never
on yours.
31. Make a folder with a few files and a subfolder, and start a claude tab there. In another
    terminal, delete the subfolder and empty one of the files. Open the tab's timeline
    (Windows `ctrl+shift+backspace`, Mac `shift+cmd+u`, or "Undo changes…" in the tab's menu): the copy at
    the top lists the deleted and changed files. Press enter twice: everything is back. Click
    Undo on the toast: it is gone again.
32. Rename a file only in its case (`notes.md` to `NOTES.md`), and a folder (`src` to `Src`),
    then open the timeline: neither is listed as deleted. Restore everything: the file
    should come back as `notes.md`, with no second file next to it.
33. Make a file read-only and restore: it should be writable again, as it was. On Windows,
    also try a file that was replaced by a shortcut-like symbolic link, if you have developer
    mode on.
34. First run: start with kennel's folder deleted (see above; that forgets your tabs and
    settings in kennel, not your sessions). The welcome says how many
    Claude and Codex sessions it found. "Getting started" at the bottom of the sidebar ticks
    off its five items as you use their keys, says "All set", then shows "Safety nets" with
    undo, who wrote a line and the brake; set a brake from a tab's menu to tick the last.
    The first time an agent in the tab you're on starts working in a project folder, a tip
    says kennel kept a copy of that folder. Does anything get in your way?
35. Reminders and snooze: in Settings › Background set "Remind me of a tab still waiting
    after" to 10 min, let a claude tab ask you something, and go to another app. A first
    notification says it waits, and 10 minutes later one more says "claude has waited 10
    min" and what it asks. Then snooze a waiting tab (Windows `ctrl+shift+end`, Mac
    `alt+cmd+z`, or "Notifications" › "Snooze for 30 min" in its menu): its row says "snoozed till" a time, the key for
    the tab that needs you passes it by, and no notification comes for it until then.
36. Anything else that looks off, feels slow, or surprised you.
