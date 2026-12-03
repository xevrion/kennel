# Testing Kennel on Windows and macOS

Thanks for helping. Kennel is a desktop app that keeps every Claude Code and Codex session in
one window: a sidebar of tabs that come back after a restart and resume their exact session.
The basics have run on a Mac and on a Windows PC. Undo, who wrote a line and the brake have
been used by hand on Linux only so far (their automated tests also run on macOS), so those
checks matter most.

**What to send back:** for each numbered check, “works”, or what happened instead. A
screenshot or a short screen recording is the most useful thing you can send. Also say which
system you're on (for example Windows 11 24H2, or macOS 15 on an M2).

Kennel keeps only its own files (the folder is named at the end of each part). It never writes
to your `.claude` or `.codex` folders, never reads your login, and sends nothing anywhere. The
agents in its tabs talk to their own servers, as they do in any terminal.

## Windows

**Get it:** unzip `kennel-w5.zip` anywhere and double-click **`run.bat`**, not the
`.exe`: run.bat puts the shaders where the app looks for them. If you tried the first round
(`kennel-w3-full.zip`), quit that Kennel first; your tabs and settings carry over.

Windows may say “Windows protected your PC”, because this test build isn't signed. Click
**More info**, then **Run anyway**.

New in this round: tabs run on Kennel's own copy of the Windows console host (`conpty.dll` and
the `x64` folder beside the exe, from Microsoft's open source terminal), not the one Windows
ships, to see whether that brings back the status dots and notifications. If tabs don't start
or look broken, quit Kennel, rename `conpty.dll` to `conpty.dll.off`, start it again and tell
us whether that fixed it.

You need `claude` (Claude Code) installed for the Claude checks, and `codex` for the Codex
one. Shell tabs work without either.

**Keys:** new in this round, Kennel's keys on Windows stay off `Alt`, which graphics
overlays and assistant apps take for the whole system. They are `Ctrl+Shift` and a letter
instead: `Ctrl+Shift+N` new tab, `Ctrl+Shift+P` open a session, `Ctrl+Shift+A` session
library, `Ctrl+Shift+Y` the tab waiting on you, `Ctrl+Shift+X` sleep idle tabs,
`Ctrl+Shift+U` plan usage, `Ctrl+Shift+J` who wrote a line, `Ctrl+Shift+Backspace` undo, `F2` rename a tab, `Ctrl+,`
settings, `F1` every key, `Ctrl+Shift+Q` quit. Copy and paste in a terminal are
`Ctrl+Shift+C` and `Ctrl+Shift+V`. `F1` shows the rest.

Then go through the checks below. Kennel's own files are in `%LOCALAPPDATA%\kennel`; delete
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

That makes `dist/macos/Kennel.app` and opens it. You can drag it into Applications. To try a
newer version later: `git pull`, then the same build line.

If your keychain has a "Developer ID Application" certificate, the build is signed with it,
under the hardened runtime, so macOS keeps the permissions you gave Kennel (notifications,
for one) when you build it again. Without one it is signed ad hoc, and each build is a new
app to macOS. `KENNEL_SIGN_IDENTITY` names another identity, and `KENNEL_SIGN_IDENTITY=-`
signs ad hoc.

You need `claude` for the Claude checks and `codex` for the Codex one. Kennel finds them on
the `PATH` your login shell sets up, even when opened from Finder or the Dock.

**Keys:** `⌘T` new tab, `⌘O` open a session, `⇧⌘L` session library, `⌘U`
the tab waiting on you, `⌥⇧⌘S` (option) sleep idle tabs, `⌘L` plan usage,
`⌘Y` who wrote a line, `⇧⌘U` undo, `⌘,` settings, `⌘/` every key, `⌘Q` quit.

Kennel's own files are in `~/Library/Application Support/kennel`; delete that folder to start
fresh.

## The Checks

**The basics**
1. The window opens and draws: sidebar, text, icons, color emoji.
2. A new tab with a shell (new-tab key, pick a shell). Does it start, and can you type and run
   `dir` (Windows) or `ls` (Mac)?
3. A Claude tab. Does it start? Does the dot next to its name change between working
   (spinner) and waiting on you (amber ring)?
4. A Codex tab, if you have Codex. If you have other agent CLIs installed (OpenCode, Gemini CLI,
   Grok Build, Cursor CLI's `agent`, GitHub Copilot CLI, Kimi Code CLI, Amp and so on), the new tab dialog should list them by
   itself, with a line under the choice saying what waking that tab does. Open one: does it start?
5. Open a session: it lists your Claude and Codex sessions from this computer. Open an old
   one: it should resume that exact conversation.
6. The session library: your sessions by project and by day, with what each one did.

**Closing and coming back**
7. Close the window while a Claude tab is working. Kennel should keep running (Windows: an
   icon in the tray at the bottom right, maybe under the ^ arrow; Mac: an icon in the menu
   bar, and in the Dock), and the agent keeps going. Click the icon: the window comes back.
8. Open Kennel again while it's already running: the running window should come to the front,
   not a second Kennel.
9. Quit Kennel (from the tray or menu bar, or the quit key), then open it again: every tab
   comes back asleep, and the one you were on resumes its session.

**Notifications**
10. While you're in another app, let a Claude tab finish or ask you something. A notification
    should say which tab. Click it: Kennel comes to the front on that tab. (On a Mac it may
    first ask whether Kennel can send notifications.) On Windows this didn't work in the first
    round; say whether it does now, and whether check 3's dot changes.
11. The tray or menu bar menu lists the tabs waiting on you, new tab, sleep idle tabs and quit.

**Memory and sleep**
12. Each awake tab shows its memory in the sidebar. Do the numbers look sane (a Claude tab is
    often several hundred MB)? Settings › About › Footprint lists the same tabs with the same
    memory, Kennel's own memory and CPU (the CPU after about 5 seconds) and how long it took to
    start. Are they close to what Task Manager or Activity Monitor says? Click “Copy as
    Markdown” and paste it anywhere: a table, with each tab named by its program.
13. Sleep idle tabs: it says how much memory it freed, and the tabs show a hollow ring. Press
    enter in a sleeping tab: it wakes into the same session.
14. Close a tab, or put it to sleep: nothing it started should stay behind (Task Manager or
    Activity Monitor).

**Everything else**
15. Plan limits: shows your Claude and Codex limits, once a Claude tab has answered once.
    Does Claude's own bottom bar still look as it normally does?
16. Typing in a Claude tab: no lag, no stuck keys. Paste a long text. Try the emoji picker
    (Windows `Win+.`, Mac `⌃⌘ Space`).
17. Drag a file from Explorer or Finder onto a tab: its path is pasted, in quotes.
18. Settings: change the theme. The whole window follows it (on Windows the title bar too).
    The first theme, “Kennel”, is the default: graphite with amber for the tab waiting on you.
    The interface is in the system's own font (SF Pro on a Mac, Segoe UI on Windows), with
    only the “Kennel” in the sidebar's header in Kennel's own (Funnel Sans): does it look
    sharp at 12 px, with medium names for the open tab, and do the icons' thinner lines read?

**New since the first round**
19. The words: menus, buttons and titles are in Title Case (“New Tab…”, “Keep Copy”), settings,
    messages and dialog text in sentence case (“Keep agents running when the window is closed”),
    and “Kennel” has a capital. Keys read as the system writes them (`Ctrl+Shift+K` on Windows,
    `⌘P` on a Mac). Note anything that doesn't.
20. Change a key: Settings › Keys. Pick an action, press a new key: it works at once. Give it
    a key another action has: Kennel says so and offers to swap. Reset one, then all. Quit and
    reopen: your keys are still there.
21. Several tabs at once: `Ctrl`-click two tabs in the sidebar, then `Shift`-click a third
    further down. Right-click one of them: the menu sleeps, wakes, closes or moves all of them
    to a folder. Drag them together to another place.
22. Interface size: Settings, or `Ctrl+Shift+.` and `Ctrl+Shift+,` on Windows (`⌃⌘=`
    and `⌃⌘-` on a Mac). Everything gets bigger or smaller, from 80% to 150%. At 150%,
    open the new tab dialog: can you still see its Open button?
23. The new tab dialog: one row of Claude, Codex, shell and one more agent. If you have other
    agent CLIs, “More Agents (N)” (`Ctrl+M`, or `⇧⌘M` on a Mac) opens a list you can
    type into to filter. Pick one: it takes the fourth place, and is still there the next time.
24. Plan usage at the foot of the sidebar: “5h” and “Week” with thin bars, for the open
    tab's account, once a Claude tab has answered once. Hover it for when each resets; click
    it for the full list, where each tab shows its share of the 5-hour window. Do the numbers
    match what Claude itself shows for your plan?
25. The brake (only if you don't mind spending a little of your plan): in a Claude tab's menu
    (right-click it in the sidebar), “Set a Brake”, then the lowest share. Give that tab a long
    task. When its share of the 5-hour window reaches the brake, Kennel presses `Esc` in it, then
    puts it to sleep, and the inbox says so. Press `Enter` on it: it wakes into the same
    conversation. If nothing happens, say what the meter showed. If you can, also turn on
    “Stop a tab stuck in a loop” in Settings › Background and ask a background Claude tab to
    run a command that fails, again and again without changing anything, ten times: it should
    stop after the eighth, and never while it fixes something between the tries or while it
    waits on something with `sleep` between them.
26. Who wrote this? (`Ctrl+Shift+J`, `⌘Y` on a Mac, or right-click a file path a Claude tab
    printed): pick a file Claude edited in a session. Its lines are grouped by the session that
    wrote them, with what you had asked. Pick one and press `Enter`: that session opens in a tab
    with “Why did you write …?” typed in, not sent.
27. “Kennel Black”: Settings › Appearance, the second theme. The window, sidebar and terminal are
    true black.
28. Copy from a Claude tab (select, then `Ctrl+Shift+C`) and paste into Notepad or TextEdit: no
    spaces at the ends of lines, and none of the indentation Claude adds on the left.
29. Scroll up in a Claude tab while it is writing a long answer: the view stays where you
    scrolled, and doesn't jump to the top or the bottom.
30. With two or three Claude tabs awake and the open one busy writing an answer, drag the
    window's edge around for a few seconds. The open tab's text should follow smoothly, and
    Claude should keep up during the drag and redraw cleanly when you stop, without leaving
    copies of its screen in the scrollback. Then switch to another Claude tab: it should
    already fit the window.

**Undo** (only in a throwaway folder, never in real work)
First run `kennel-desktop drill` in a terminal and paste what it prints into a “Drill report”
issue: it tries undo and the brake on a throwaway project in Kennel's own state folder, never
on yours.
31. Make a folder with a few files and a subfolder, and start a Claude tab there. In another
    terminal, delete the subfolder and empty one of the files. Open the tab's timeline
    (Windows `Ctrl+Shift+Backspace`, Mac `⇧⌘U`, or “Undo Changes…” in the tab's menu): the copy at
    the top lists the deleted and changed files. Press `Enter` twice: everything is back. Click
    Undo on the toast: it is gone again.
32. Rename a file only in its case (`notes.md` to `NOTES.md`), and a folder (`src` to `Src`),
    then open the timeline: neither is listed as deleted. Restore everything: the file
    should come back as `notes.md`, with no second file next to it.
33. Make a file read-only and restore: it should be writable again, as it was. On Windows,
    also try a file that was replaced by a shortcut-like symbolic link, if you have developer
    mode on.
34. First run: start with Kennel's folder deleted (see above; that forgets your tabs and
    settings in Kennel, not your sessions). The welcome says how many
    Claude and Codex sessions it found. “Getting Started” at the bottom of the sidebar ticks
    off its five items as you use their keys, says “All set”, then shows “Safety Nets” with
    undo, who wrote a line and the brake; set a brake from a tab's menu to tick the last.
    The first time an agent in the tab you're on starts working in a project folder, a tip
    says Kennel kept a copy of that folder. Does anything get in your way?
35. Reminders and snooze: in Settings › Background set “Remind me of a tab still waiting
    after” to 10 minutes, let a Claude tab ask you something, and go to another app. A first
    notification says it waits, and 10 minutes later one more says “Claude has waited 10
    minutes” and what it asks. Then snooze a waiting tab (Windows `Ctrl+Shift+End`, Mac
    `⌥⌘Z`, or “Notifications” › “Snooze for 30 Minutes” in its menu): its row says “snoozed till” a time, the key for
    the tab that needs you passes it by, and no notification comes for it until then.

**Screen readers** (only if you use one, or don't mind turning one on for ten minutes)
Turn it on with `⌘F5` on a Mac (VoiceOver), `Win+Ctrl+Enter` on Windows (Narrator), or
`Super+Alt+S` on GNOME (Orca). The same keys turn it off. Below, VO is `Ctrl+Option` on a Mac
and the Narrator key is `Caps Lock` or `Insert`. Open a shell tab in a folder with a few files
before you start.
36. Click into the shell tab's terminal. The reader should say its name and what it is: “*folder*,
    Shell”, then “text area” (VoiceOver), “document” (Narrator) or “terminal” (Orca). Say
    exactly what it said. If it says nothing, or reads the whole window, that is the bug.
37. Run `ls` (Mac, Linux) or `dir` (Windows). Then ask for the current line: `VO+L` on a Mac,
    `Narrator+I` on Windows, `8` on the number pad (or `Caps Lock+I` with the laptop layout)
    with Orca. It should read the line the cursor is on, the prompt. Then read everything:
    `VO+A`, `Narrator+R`, or `+` on the number pad (`Caps Lock+;`) with Orca. It should read
    the files `ls` printed, line by line, with no rows of blanks. If one of these keys does
    nothing, use your reader's own “read line” and “read all” and say which you used. Did it
    speak the new output by itself, as it came, or only when you asked? Both are worth knowing.
38. Type `echo one two three` without pressing `Enter`, then press `Left` a few times. Does the
    reader say the character the cursor moves past? Press `Enter`.
39. Run `seq 1 200` (Mac, Linux) or `1..200` in PowerShell, then scroll up in the terminal
    with the mouse or trackpad and read everything again: it should read the numbers in view,
    not the last ones. Scroll back to the bottom.
40. In a Claude tab, ask it something short. While it works, does the reader keep talking over
    itself, or lag far behind? When it is done, read everything: is Claude's answer there?
41. Close a tab that is running (the close key, `⌘W` on a Mac). The question should be read as
    an alert: its title (“Close …?”), then what closing does. Is what closing does read once,
    not twice in a row? Press `Esc`.
42. Open settings and the sidebar with the keyboard (`⌘,` on a Mac, `Ctrl+,` on Windows; then
    `Ctrl+F6`, or `⌘F6` on a Mac, from the terminal for the sidebar) and move with `Tab`: does
    every button and switch say its name? Say which ones say nothing, or the wrong thing.
43. Anything else that looks off, feels slow, or surprised you.
