// Every key kennel binds that you can change: what each one does, under the
// id keys.json names it by, where it works, and the keys each system starts
// with. The rest of the app shows keys through `first` and `shown`, so a key
// moved in keys.json shows everywhere: the key sheet, tooltips, buttons,
// hints and toasts.
//
// Keys that only mean something inside one surface (arrows, enter and esc in
// a dialog, y and n in a confirm, enter in the find bar) are fixed and stay
// in actions.rs and the surfaces that bind them.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use gpui_kit::{
    Action, App, KeyBinding, KeyBindingContextPredicate, PlatformKeyboardMapper, Unbind,
};

use crate::actions::{
    ByDay, CARD, CONTEXT, ClosePane, CloseTab, CloseWindow, CompareRace, CopyAnswer, CopyReceipt,
    CopySessionId, CopyTranscriptPath, ENV, FocusControls, FocusPaneDown, FocusPaneLeft,
    FocusPaneRight, FocusPaneUp, FocusTask, ForkSession, HandOffSession, Help, HideSleeping, INBOX,
    InterfaceBigger, InterfaceReset, InterfaceSmaller, LIBRARY, LIST, MoreAgents, MoveTabDown,
    MoveTabUp, NEW_TAB, NeedsYou, NewFolder, NewTab, NextAgent, NextSpan, NextTab, NoteTab,
    OpenInEditor, OpenLibrary, OpenSession, PICKER, PeekTab, PrevTab, QueueMessage, QuickSwitch,
    Quit, RACE, RenameTab, ReopenTab, RetryTab, SavedPrompts, SelectTab, Settings, ShowInbox,
    ShowTimeline, ShowUsage, SleepIdle, SleepTab, SnoozeTab, SplitPane, Submit, TIMELINE,
    ThisFolder, ToggleFullScreen, ToggleMini, ToggleRace, ToggleSidebar, ToggleWorktree, WakeTab,
    WatchTab, WhoWrote, ZoomIn, ZoomOut, ZoomPane, ZoomReset,
};
use crate::actions::{NextWorkspace, PrevWorkspace, SPACES, ShowWorkspaces, SwitchAccount};
use crate::keymap_file::{self, Problem};
use crate::platform::System;
use crate::terminal::{
    ClearScreen, CopySelection, DeleteToLineStart, FIND_CONTEXT, KEY_CONTEXT, LineEnd, LineStart,
    OpenFind, Paste, ResetTerminal, SelectAll, ShowHints, ToggleFindCase, ToggleFindRegex,
    WordBack, WordForward,
};
use crate::ui::mini::MINI;
use crate::ui::quicklook::{CloseLook, LOOK_CONTEXT, LookAtImages};

// One thing a key can do.
pub struct Entry {
    // Its name in keys.json.
    pub id: &'static str,
    // What it does, as the settings page lists it.
    pub name: &'static str,
    // Where its keys work, as a key context, and what they run there. The
    // first is the action itself, which a click on its line in the key
    // sheet runs. A second lets the same key close what it opened.
    pub binds: &'static [(&'static str, &'static dyn Action)],
}

impl Entry {
    // Whether its keys work while a terminal has focus, where the programs
    // in the tabs have keys of their own.
    pub fn in_terminal(&self) -> bool {
        self.binds
            .iter()
            .any(|&(context, _)| context == CONTEXT || context == KEY_CONTEXT)
    }

    // Whether its keys work where something takes typing: a terminal, or a
    // dialog's text fields. GPUI runs a matching key before a field gets
    // the character, so a key without a modifier would eat that letter.
    pub fn takes_typing(&self) -> bool {
        self.binds.iter().any(|&(context, _)| {
            [
                CONTEXT,
                KEY_CONTEXT,
                NEW_TAB,
                ENV,
                FIND_CONTEXT,
                LIBRARY,
                PICKER,
            ]
            .contains(&context)
        })
    }
}

// In the order of the key sheet, roughly. keys.json names them by id, so an
// id never changes once it has shipped.
pub const ENTRIES: &[Entry] = &[
    Entry {
        id: "new-tab",
        name: "New tab",
        binds: &[(CONTEXT, &NewTab)],
    },
    Entry {
        id: "open-session",
        name: "Open a session",
        binds: &[(CONTEXT, &OpenSession)],
    },
    Entry {
        id: "library",
        name: "Every session, in the library",
        binds: &[(CONTEXT, &OpenLibrary)],
    },
    // In the picker and the library it copies the highlighted session's
    // answer (picker.rs, session_keys).
    Entry {
        id: "copy-answer",
        name: "Copy the agent's last answer",
        binds: &[(CONTEXT, &CopyAnswer)],
    },
    Entry {
        id: "open-in-editor",
        name: "Open the tab's folder in your editor",
        binds: &[(CONTEXT, &OpenInEditor)],
    },
    Entry {
        id: "quick-switch",
        name: "Go to a tab or folder by name",
        binds: &[(CONTEXT, &QuickSwitch)],
    },
    Entry {
        id: "needs-you",
        name: "Go to the tab that needs you",
        binds: &[(CONTEXT, &NeedsYou)],
    },
    Entry {
        id: "inbox",
        name: "Inbox",
        binds: &[(CONTEXT, &ShowInbox)],
    },
    // On the inbox's selected row and the timeline's selected copy.
    Entry {
        id: "copy-receipt",
        name: "Inbox, timeline and race: copy what the turn did as Markdown",
        binds: &[
            (INBOX, &CopyReceipt),
            (TIMELINE, &CopyReceipt),
            (RACE, &CopyReceipt),
        ],
    },
    Entry {
        id: "snooze-tab",
        name: "Snooze the tab",
        binds: &[(CONTEXT, &SnoozeTab)],
    },
    Entry {
        id: "queue-message",
        name: "Send a message when the agent is free",
        binds: &[(CONTEXT, &QueueMessage)],
    },
    // The tab's session, or in the library the highlighted one.
    Entry {
        id: "hand-off",
        name: "Continue the session in another agent or account",
        binds: &[(CONTEXT, &HandOffSession), (LIBRARY, &HandOffSession)],
    },
    // The active tab's account menu (ui/account_menu.rs).
    Entry {
        id: "switch-account",
        name: "Switch this tab's account",
        binds: &[(CONTEXT, &SwitchAccount)],
    },
    // Held: the tab you were on before, and pressed again the one before
    // that, until its modifiers are let go (ui/glance.rs).
    Entry {
        id: "peek-tab",
        name: "Peek at the tab you were on before",
        binds: &[(CONTEXT, &PeekTab)],
    },
    Entry {
        id: "next-tab",
        name: "Next tab",
        binds: &[(CONTEXT, &NextTab)],
    },
    Entry {
        id: "prev-tab",
        name: "Previous tab",
        binds: &[(CONTEXT, &PrevTab)],
    },
    Entry {
        id: "select-tab-1",
        name: "Go to tab 1",
        binds: &[(CONTEXT, &SelectTab(0))],
    },
    Entry {
        id: "select-tab-2",
        name: "Go to tab 2",
        binds: &[(CONTEXT, &SelectTab(1))],
    },
    Entry {
        id: "select-tab-3",
        name: "Go to tab 3",
        binds: &[(CONTEXT, &SelectTab(2))],
    },
    Entry {
        id: "select-tab-4",
        name: "Go to tab 4",
        binds: &[(CONTEXT, &SelectTab(3))],
    },
    Entry {
        id: "select-tab-5",
        name: "Go to tab 5",
        binds: &[(CONTEXT, &SelectTab(4))],
    },
    Entry {
        id: "select-tab-6",
        name: "Go to tab 6",
        binds: &[(CONTEXT, &SelectTab(5))],
    },
    Entry {
        id: "select-tab-7",
        name: "Go to tab 7",
        binds: &[(CONTEXT, &SelectTab(6))],
    },
    Entry {
        id: "select-tab-8",
        name: "Go to tab 8",
        binds: &[(CONTEXT, &SelectTab(7))],
    },
    Entry {
        id: "select-tab-9",
        name: "Go to the last tab",
        binds: &[(CONTEXT, &SelectTab(8))],
    },
    Entry {
        id: "move-tab-down",
        name: "Move the tab down",
        binds: &[(CONTEXT, &MoveTabDown)],
    },
    Entry {
        id: "move-tab-up",
        name: "Move the tab up",
        binds: &[(CONTEXT, &MoveTabUp)],
    },
    Entry {
        id: "rename-tab",
        name: "Rename the tab",
        binds: &[(CONTEXT, &RenameTab)],
    },
    Entry {
        id: "note-tab",
        name: "Note on the tab",
        binds: &[(CONTEXT, &NoteTab)],
    },
    Entry {
        id: "watch-tab",
        name: "Notify me when the tab prints some text",
        binds: &[(CONTEXT, &WatchTab)],
    },
    Entry {
        id: "saved-prompts",
        name: "Type a saved prompt into the tab",
        binds: &[(CONTEXT, &SavedPrompts)],
    },
    Entry {
        id: "sleep-tab",
        name: "Sleep the tab",
        binds: &[(CONTEXT, &SleepTab)],
    },
    Entry {
        id: "sleep-idle",
        name: "Sleep every idle tab but this one",
        binds: &[(CONTEXT, &SleepIdle)],
    },
    // On a sleeping, exited or failed tab's card, and on tabs selected in
    // the sidebar, where no terminal has focus.
    Entry {
        id: "wake-tab",
        name: "Wake a sleeping tab or the selected tabs",
        binds: &[(CARD, &WakeTab), (LIST, &WakeTab)],
    },
    Entry {
        id: "retry-tab",
        name: "Try a failed start again, on its card",
        binds: &[(CARD, &RetryTab)],
    },
    Entry {
        id: "close-tab",
        name: "Close the tab",
        binds: &[(CONTEXT, &CloseTab)],
    },
    Entry {
        id: "reopen-tab",
        name: "Reopen the tab you closed",
        binds: &[(CONTEXT, &ReopenTab)],
    },
    Entry {
        id: "who-wrote",
        name: "Who wrote a line of a file",
        binds: &[(CONTEXT, &WhoWrote)],
    },
    Entry {
        id: "timeline",
        name: "Undo what an agent did, from the tab's timeline",
        binds: &[(CONTEXT, &ShowTimeline)],
    },
    // From a race's lane, or anywhere once one is open.
    Entry {
        id: "compare-race",
        name: "Compare the lanes of a race",
        binds: &[(CONTEXT, &CompareRace)],
    },
    Entry {
        id: "new-folder",
        name: "New folder",
        binds: &[(CONTEXT, &NewFolder)],
    },
    Entry {
        id: "toggle-sidebar",
        name: "Show or hide the sidebar",
        binds: &[(CONTEXT, &ToggleSidebar)],
    },
    Entry {
        id: "full-screen",
        name: "Full screen",
        binds: &[(CONTEXT, &ToggleFullScreen)],
    },
    // Handled for the whole app too (main.rs), so the View menu works while
    // the main window is closed, and in the mini window, so its key hides
    // it where it has the keys (Linux).
    Entry {
        id: "mini-window",
        name: "Show or hide the mini window",
        binds: &[(CONTEXT, &ToggleMini), (MINI, &ToggleMini)],
    },
    // Split view (ui/panes.rs). Splitting opens the switcher to pick what
    // goes in the new pane; esc there leaves the layout as it was.
    Entry {
        id: "split-pane",
        name: "Split the pane, and pick a tab for the new one",
        binds: &[(CONTEXT, &SplitPane)],
    },
    Entry {
        id: "close-pane",
        name: "Close the pane, its tab keeps running",
        binds: &[(CONTEXT, &ClosePane)],
    },
    Entry {
        id: "focus-pane-left",
        name: "Go to the pane on the left",
        binds: &[(CONTEXT, &FocusPaneLeft)],
    },
    Entry {
        id: "focus-pane-right",
        name: "Go to the pane on the right",
        binds: &[(CONTEXT, &FocusPaneRight)],
    },
    Entry {
        id: "focus-pane-up",
        name: "Go to the pane above",
        binds: &[(CONTEXT, &FocusPaneUp)],
    },
    Entry {
        id: "focus-pane-down",
        name: "Go to the pane below",
        binds: &[(CONTEXT, &FocusPaneDown)],
    },
    Entry {
        id: "zoom-pane",
        name: "Show only this pane, or every pane again",
        binds: &[(CONTEXT, &ZoomPane)],
    },
    // Workspaces (ui/workspaces.rs). Pressed again, the switcher closes.
    Entry {
        id: "workspaces",
        name: "Workspaces",
        binds: &[(CONTEXT, &ShowWorkspaces), (SPACES, &ShowWorkspaces)],
    },
    Entry {
        id: "next-workspace",
        name: "Next workspace",
        binds: &[(CONTEXT, &NextWorkspace)],
    },
    Entry {
        id: "prev-workspace",
        name: "Previous workspace",
        binds: &[(CONTEXT, &PrevWorkspace)],
    },
    // From the terminal to the window's own buttons, where tab goes on
    // from one to the next; pressed again, or esc, back to the terminal.
    Entry {
        id: "focus-controls",
        name: "Move the keys to the buttons and back",
        binds: &[(CONTEXT, &FocusControls)],
    },
    // Pressed again in the quick look, it closes it.
    Entry {
        id: "show-images",
        name: "Look at the tab's images",
        binds: &[(CONTEXT, &LookAtImages), (LOOK_CONTEXT, &CloseLook)],
    },
    Entry {
        id: "hide-sleeping",
        name: "Hide or show sleeping tabs",
        binds: &[(CONTEXT, &HideSleeping)],
    },
    Entry {
        id: "show-usage",
        name: "Plan usage",
        binds: &[(CONTEXT, &ShowUsage)],
    },
    Entry {
        id: "zoom-in",
        name: "Terminal font bigger",
        binds: &[(CONTEXT, &ZoomIn)],
    },
    Entry {
        id: "zoom-out",
        name: "Terminal font smaller",
        binds: &[(CONTEXT, &ZoomOut)],
    },
    Entry {
        id: "zoom-reset",
        name: "Terminal font back to its size",
        binds: &[(CONTEXT, &ZoomReset)],
    },
    Entry {
        id: "interface-bigger",
        name: "Interface bigger",
        binds: &[(CONTEXT, &InterfaceBigger)],
    },
    Entry {
        id: "interface-smaller",
        name: "Interface smaller",
        binds: &[(CONTEXT, &InterfaceSmaller)],
    },
    Entry {
        id: "interface-reset",
        name: "Interface back to 100%",
        binds: &[(CONTEXT, &InterfaceReset)],
    },
    Entry {
        id: "copy",
        name: "Copy, in a terminal",
        binds: &[(KEY_CONTEXT, &CopySelection)],
    },
    Entry {
        id: "paste",
        name: "Paste, in a terminal",
        binds: &[(KEY_CONTEXT, &Paste)],
    },
    Entry {
        id: "select-all",
        name: "Select all, in a terminal",
        binds: &[(KEY_CONTEXT, &SelectAll)],
    },
    Entry {
        id: "clear-screen",
        name: "Clear the terminal and its scrollback",
        binds: &[(KEY_CONTEXT, &ClearScreen)],
    },
    Entry {
        id: "reset-terminal",
        name: "Reset the terminal a program left stuck",
        binds: &[(KEY_CONTEXT, &ResetTerminal)],
    },
    // The Mac's text field keys, sent to the prompt as the bytes shells,
    // claude and codex read for them (terminal/input.rs, edit_bytes).
    // Linux and Windows have home, end and ctrl with an arrow for these
    // already, and the program in the tab reads those itself.
    Entry {
        id: "line-start",
        name: "To the start of the line",
        binds: &[(KEY_CONTEXT, &LineStart)],
    },
    Entry {
        id: "line-end",
        name: "To the end of the line",
        binds: &[(KEY_CONTEXT, &LineEnd)],
    },
    Entry {
        id: "word-back",
        name: "Back a word",
        binds: &[(KEY_CONTEXT, &WordBack)],
    },
    Entry {
        id: "word-forward",
        name: "Forward a word",
        binds: &[(KEY_CONTEXT, &WordForward)],
    },
    Entry {
        id: "delete-to-line-start",
        name: "Delete back to the start of the line",
        binds: &[(KEY_CONTEXT, &DeleteToLineStart)],
    },
    // Again while the find bar has focus, it selects the query to type
    // over.
    Entry {
        id: "find",
        name: "Find in the terminal",
        binds: &[(KEY_CONTEXT, &OpenFind), (FIND_CONTEXT, &OpenFind)],
    },
    // The find bar's two toggles, while it has focus.
    Entry {
        id: "find-case",
        name: "Match case in find",
        binds: &[(FIND_CONTEXT, &ToggleFindCase)],
    },
    Entry {
        id: "find-regex",
        name: "Find by regex",
        binds: &[(FIND_CONTEXT, &ToggleFindRegex)],
    },
    // Pressed again while the labels are up, it puts them away.
    Entry {
        id: "hints",
        name: "Pick a path, link or id on screen by keyboard",
        binds: &[(KEY_CONTEXT, &ShowHints)],
    },
    Entry {
        id: "settings",
        name: "Settings",
        binds: &[(CONTEXT, &Settings)],
    },
    Entry {
        id: "help",
        name: "All keys",
        binds: &[(CONTEXT, &Help)],
    },
    Entry {
        id: "quit",
        name: "Quit",
        binds: &[(CONTEXT, &Quit)],
    },
    Entry {
        id: "close-window",
        name: "Close the window, tabs keep running",
        binds: &[(CONTEXT, &CloseWindow)],
    },
    // In the new tab dialog, where no terminal has focus.
    Entry {
        id: "toggle-worktree",
        name: "New tab dialog: in a new worktree",
        binds: &[(NEW_TAB, &ToggleWorktree)],
    },
    Entry {
        id: "toggle-race",
        name: "New tab dialog: race the task across agents",
        binds: &[(NEW_TAB, &ToggleRace)],
    },
    Entry {
        id: "focus-task",
        name: "New tab dialog: the task field",
        binds: &[(NEW_TAB, &FocusTask)],
    },
    Entry {
        id: "more-agents",
        name: "New tab dialog: more agents",
        binds: &[(NEW_TAB, &MoreAgents)],
    },
    // In the folder environment dialog, where enter makes a new line.
    Entry {
        id: "env-save",
        name: "Folder environment: save",
        binds: &[(ENV, &Submit)],
    },
    // In the session library, where no terminal has focus.
    Entry {
        id: "library-days",
        name: "Library: by project, by day or usage",
        binds: &[(LIBRARY, &ByDay)],
    },
    Entry {
        id: "library-folder",
        name: "Library: this project or every one",
        binds: &[(LIBRARY, &ThisFolder)],
    },
    Entry {
        id: "library-agent",
        name: "Library: every agent, Claude, Codex",
        binds: &[(LIBRARY, &NextAgent)],
    },
    Entry {
        id: "library-span",
        name: "Library usage: 7, 14 or 30 days",
        binds: &[(LIBRARY, &NextSpan)],
    },
    // On the highlighted session, in the picker and the library alike.
    Entry {
        id: "session-fork",
        name: "Selected session: fork the claude session into a new tab",
        binds: &[(PICKER, &ForkSession), (LIBRARY, &ForkSession)],
    },
    Entry {
        id: "session-copy-id",
        name: "Selected session: copy its id",
        binds: &[(PICKER, &CopySessionId), (LIBRARY, &CopySessionId)],
    },
    Entry {
        id: "session-copy-path",
        name: "Selected session: copy its transcript's path",
        binds: &[
            (PICKER, &CopyTranscriptPath),
            (LIBRARY, &CopyTranscriptPath),
        ],
    },
];

type Table = &'static [(&'static str, &'static [&'static str])];

// Linux, as kennel has always had it. Claude and codex use the ctrl+letter
// keys and alt+o, alt+r, alt+p, alt+t, alt+b, alt+f, alt+d, alt+up,
// alt+down and alt+enter, so none of those are here outside a card or a
// dialog, where no terminal has focus. Neither are function keys, which
// htop and mc use in shell tabs.
const LINUX: Table = &[
    ("new-tab", &["alt+n"]),
    ("open-session", &["alt+g", "ctrl+shift+p"]),
    // Every session, a bigger alt+g. Nothing in a tab uses alt+shift+g.
    ("library", &["alt+shift+g"]),
    // y for why. Not alt+y, which the shell's line editor yanks with.
    ("who-wrote", &["alt+shift+y"]),
    // a for answer. Not alt+a, which queues a message.
    ("copy-answer", &["alt+shift+a"]),
    // d for directory, with shift: claude and codex take alt+d, and
    // alt+shift+o watches the tab.
    ("open-in-editor", &["alt+shift+d"]),
    // Not ctrl+k: claude, codex and the shell all kill to the end of the
    // line with it, and alt+k is the previous tab.
    ("quick-switch", &["ctrl+shift+k"]),
    // Not ctrl+shift+u: input methods like IBus keep it for typing unicode
    // by its code.
    ("needs-you", &["alt+u"]),
    // What happened in the other tabs: i for inbox.
    ("inbox", &["alt+i"]),
    // s for snooze, with shift: alt+s alone shows and hides the sidebar.
    ("snooze-tab", &["alt+shift+s"]),
    // A message for when the agent is free, as in "after". Not alt+m, which
    // claude takes for its modes, nor alt+q, which quits.
    ("queue-message", &["alt+a"]),
    // A new tab, somewhere else: alt+n with shift. Neither claude nor codex
    // takes it; readline reads it as M-n (history search), as it does the
    // other alt+shift keys here.
    ("hand-off", &["alt+shift+n"]),
    // Beside alt+l, the plan's usage, which says which account runs low.
    ("switch-account", &["alt+shift+l"]),
    // v for view, held, with shift as kennel's other keys beside the
    // agents' alt keys. A shell's line editor has nothing on it; whether
    // claude or codex use it is not checked yet (TODO.md).
    ("peek-tab", &["alt+shift+v"]),
    ("next-tab", &["alt+j", "ctrl+tab"]),
    ("prev-tab", &["alt+k", "ctrl+shift+tab"]),
    ("select-tab-1", &["ctrl+1"]),
    ("select-tab-2", &["ctrl+2"]),
    ("select-tab-3", &["ctrl+3"]),
    ("select-tab-4", &["ctrl+4"]),
    ("select-tab-5", &["ctrl+5"]),
    ("select-tab-6", &["ctrl+6"]),
    ("select-tab-7", &["ctrl+7"]),
    ("select-tab-8", &["ctrl+8"]),
    ("select-tab-9", &["ctrl+9"]),
    ("move-tab-down", &["alt+shift+j"]),
    ("move-tab-up", &["alt+shift+k"]),
    ("rename-tab", &["alt+e"]),
    // Next to alt+e, which renames.
    ("note-tab", &["alt+shift+e"]),
    // o for output. Claude takes alt+o, not alt+shift+o.
    ("watch-tab", &["alt+shift+o"]),
    // t for type. Neither claude, codex nor a shell's line editor takes
    // alt+shift+t; alt+shift+p is the picker's for a transcript's path.
    ("saved-prompts", &["alt+shift+t"]),
    ("sleep-tab", &["alt+z"]),
    ("sleep-idle", &["alt+shift+z"]),
    ("wake-tab", &["enter"]),
    // Free on a card, though claude and codex use it in a terminal.
    ("retry-tab", &["alt+r"]),
    ("close-tab", &["alt+w", "ctrl+shift+w"]),
    // Like a browser: the tab closed last comes back. New tabs are alt+n.
    ("reopen-tab", &["ctrl+shift+t"]),
    // u for undo, beside alt+u. Neither claude, codex nor a shell's line
    // editor takes alt+shift+u.
    ("timeline", &["alt+shift+u"]),
    // r for race.
    ("compare-race", &["alt+shift+r"]),
    ("new-folder", &["ctrl+shift+n"]),
    ("toggle-sidebar", &["alt+s"]),
    ("mini-window", &["alt+shift+m"]),
    // A line between two panes, with ctrl+shift, which a terminal can't
    // tell from ctrl+\ and so leaves to kennel. | is shift+\ on most
    // layouts, so both spellings are bound.
    ("split-pane", &["ctrl+shift+\\", "ctrl+|"]),
    // alt+w closes the tab; with shift only its pane.
    ("close-pane", &["alt+shift+w"]),
    // claude and codex take alt+up and alt+down, never with shift, and a
    // shell's line editor leaves alt+shift with an arrow alone.
    ("focus-pane-left", &["alt+shift+left"]),
    ("focus-pane-right", &["alt+shift+right"]),
    ("focus-pane-up", &["alt+shift+up"]),
    ("focus-pane-down", &["alt+shift+down"]),
    // f for full.
    ("zoom-pane", &["alt+shift+f"]),
    // Enter, as alt+enter fills the screen in Windows Terminal, with shift:
    // claude and codex take alt+enter for a new line. Not f11, which full
    // screen programs in a shell tab use.
    ("full-screen", &["alt+shift+enter"]),
    // Space for a list to pick from, as a launcher opens. claude, codex
    // and a shell's line editor leave alt+shift+space alone (alt+shift+o
    // watches a tab), and with page down and up alt+shift moves between
    // workspaces as alt+j and alt+k move between tabs.
    ("workspaces", &["alt+shift+space"]),
    ("next-workspace", &["alt+shift+pagedown"]),
    ("prev-workspace", &["alt+shift+pageup"]),
    // f6 moves between the parts of a window in browsers and file
    // managers. With ctrl, since programs in a terminal (file managers,
    // process viewers) take f6 itself.
    ("focus-controls", &["ctrl+f6"]),
    // Beside alt+i for the inbox. Not taken by claude, codex or a shell's
    // line editor.
    ("show-images", &["alt+shift+i"]),
    ("hide-sleeping", &["alt+shift+h"]),
    // Plan limits, as in usage limits.
    ("show-usage", &["alt+l"]),
    // The terminal font, like in Ghostty and browsers. Plus is shift+= on
    // most layouts, so both spellings are bound.
    ("zoom-in", &["ctrl+=", "ctrl++", "ctrl+shift+="]),
    ("zoom-out", &["ctrl+-"]),
    ("zoom-reset", &["ctrl+0"]),
    // The whole interface: the same keys on alt, kennel's own modifier, so
    // ctrl stays the terminal font's. Claude, codex and the shells' line
    // editors leave alt with these keys alone.
    ("interface-bigger", &["alt+=", "alt++", "alt+shift+="]),
    ("interface-smaller", &["alt+-"]),
    ("interface-reset", &["alt+0"]),
    // Never ctrl+v: claude reads it itself to paste images.
    ("copy", &["ctrl+shift+c"]),
    ("paste", &["ctrl+shift+v", "shift+insert"]),
    // With shift, as copy and paste are: a program in the tab can't tell
    // ctrl+shift and a letter from ctrl and the letter, so it never takes
    // them, and ctrl+a and ctrl+l stay the program's own.
    ("select-all", &["ctrl+shift+a"]),
    ("clear-screen", &["ctrl+shift+l"]),
    // r for reset, by ctrl+shift+l, which clears. A program can't tell it
    // from ctrl+r, so it never takes it, and ctrl+r stays the history
    // search of claude and the shells.
    ("reset-terminal", &["ctrl+shift+r"]),
    ("line-start", &[]),
    ("line-end", &[]),
    ("word-back", &[]),
    ("word-forward", &[]),
    // ctrl+u does it in every shell; this is for hands used to a Mac's
    // cmd+backspace. ctrl+backspace stays the program's.
    ("delete-to-line-start", &["ctrl+shift+backspace"]),
    ("find", &["ctrl+shift+f"]),
    // As in code editors' find. The bar's field has the keys, not the
    // terminal, so alt and a letter take nothing from the program.
    ("find-case", &["alt+c"]),
    ("find-regex", &["alt+r"]),
    // h for hints. zsh has run-help on it, which keys.json can give back;
    // whether claude or codex use it is not checked yet (TODO.md).
    ("hints", &["alt+h"]),
    ("settings", &["ctrl+,"]),
    ("help", &["alt+/", "alt+shift+/", "alt+?"]),
    // As in GNOME Terminal and Konsole. Not ctrl+q, which programs in a
    // terminal take for themselves.
    ("quit", &["alt+q", "ctrl+shift+q"]),
    // The compositor closes windows.
    ("close-window", &[]),
    // No terminal has focus in the new tab dialog, so alt+b, alt+t and
    // alt+m are free there.
    ("toggle-worktree", &["alt+b"]),
    ("toggle-race", &["alt+r"]),
    ("focus-task", &["alt+t"]),
    ("more-agents", &["alt+m"]),
    ("env-save", &["ctrl+s"]),
    // In the library no terminal has focus: d for day, f for folder, c for
    // claude or codex.
    ("library-days", &["alt+d"]),
    ("library-folder", &["alt+f"]),
    ("library-agent", &["alt+c"]),
    // p for period: how many days the usage view goes back.
    ("library-span", &["alt+p"]),
    // In the picker and the library: b for branching off, c to copy the
    // id, p for the path. alt+c alone is the library's agent switch.
    ("session-fork", &["alt+shift+b"]),
    ("session-copy-id", &["alt+shift+c"]),
    ("session-copy-path", &["alt+shift+p"]),
    // m for Markdown. The inbox and the timeline have no text field and
    // no terminal in focus, so a letter alone is free, as r and s are in
    // the inbox.
    ("copy-receipt", &["m"]),
];

// Windows: no alt at all. Programs running in the background take alt keys
// for the whole system, so a press never reaches kennel: graphics overlays
// (alt+z, alt+r, alt+f1 to alt+f3, alt+f9, alt+f10) and assistants
// (alt+space, alt+g). alt+shift is no way out either, since it switches the
// keyboard layout for anyone with two. So kennel's own keys are ctrl+shift
// and a letter, which a terminal program can't tell from ctrl and the letter
// and so never uses, mostly Linux's letter with ctrl+shift for alt. Windows
// Terminal binds the same kind of keys, and kennel takes them for the same
// things (tabs, close, find, copy and paste) or for things Terminal has and
// kennel doesn't (select all, mark mode, duplicate a tab); the letters it
// leaves free cover the rest. Not e, g, i, l, o, r or s, which graphics
// drivers' recorders take with ctrl+shift (record, stream, screenshot,
// overlay, logging, replay). Where Windows itself has a key for something,
// kennel uses it: f1 for help, f2 to rename, ctrl+pgdn and ctrl+pgup for
// the next and previous tab, with shift to move one, as in browsers.
//
// Dialogs and cards have no terminal in focus, so there ctrl and a letter is
// free, the Mac's keys with ctrl for cmd. Not ctrl+f in the library: its
// search field takes that.
const WINDOWS: Table = &[
    ("new-tab", &["ctrl+shift+n"]),
    ("open-session", &["ctrl+shift+p"]),
    // Every session there is: a for all.
    ("library", &["ctrl+shift+a"]),
    // The one letter left free; y, for why, is the tab that needs you.
    ("who-wrote", &["ctrl+shift+j"]),
    // A bigger copy than ctrl+insert, as the Windows console copies. No
    // ctrl+shift letter is left: ctrl+shift+l is a recorder's.
    ("copy-answer", &["ctrl+shift+insert"]),
    // Every ctrl+shift letter is taken or a recorder's, o among them, so
    // home, as in the project's home, beside end, which snoozes.
    ("open-in-editor", &["ctrl+shift+home"]),
    ("quick-switch", &["ctrl+shift+k"]),
    // y for you.
    ("needs-you", &["ctrl+shift+y"]),
    // m for messages: what finished, asked or exited.
    ("inbox", &["ctrl+shift+m"]),
    // Every ctrl+shift letter left is a recorder's (r and s among them),
    // so it is end, as in putting the tab off to the end.
    ("snooze-tab", &["ctrl+shift+end"]),
    // Enter sends; with ctrl+shift it waits for the agent to be free.
    ("queue-message", &["ctrl+shift+enter"]),
    // Beside f2 and shift+f2, which rename the tab and note it. Every
    // ctrl+shift letter is taken already or a recorder's, o among them.
    ("hand-off", &["ctrl+shift+f2"]),
    // Beside ctrl+shift+f2, which continues a session elsewhere; every
    // ctrl+shift letter is taken or a recorder's.
    ("switch-account", &["ctrl+shift+f4"]),
    // Held. ctrl+shift+v pastes and every other ctrl+shift letter is taken
    // or a recorder's, so a function key no console program takes with
    // ctrl+shift.
    ("peek-tab", &["ctrl+shift+f8"]),
    ("next-tab", &["ctrl+tab", "ctrl+pagedown"]),
    ("prev-tab", &["ctrl+shift+tab", "ctrl+pageup"]),
    ("select-tab-1", &["ctrl+1"]),
    ("select-tab-2", &["ctrl+2"]),
    ("select-tab-3", &["ctrl+3"]),
    ("select-tab-4", &["ctrl+4"]),
    ("select-tab-5", &["ctrl+5"]),
    ("select-tab-6", &["ctrl+6"]),
    ("select-tab-7", &["ctrl+7"]),
    ("select-tab-8", &["ctrl+8"]),
    ("select-tab-9", &["ctrl+9"]),
    ("move-tab-down", &["ctrl+shift+pagedown"]),
    ("move-tab-up", &["ctrl+shift+pageup"]),
    ("rename-tab", &["f2"]),
    ("note-tab", &["shift+f2"]),
    // With the other keys for the tab on f2. Not ctrl+shift+o, which
    // graphics drivers' recorders take.
    ("watch-tab", &["ctrl+shift+f3"]),
    // With the other keys for the tab on f2 to f4 (ctrl+shift+f4 switches
    // its account): every ctrl+shift letter is taken or a recorder's.
    ("saved-prompts", &["ctrl+shift+f5"]),
    ("sleep-tab", &["ctrl+shift+z"]),
    // Next to ctrl+shift+z, which sleeps the one tab.
    ("sleep-idle", &["ctrl+shift+x"]),
    ("wake-tab", &["enter"]),
    ("retry-tab", &["ctrl+r"]),
    ("close-tab", &["ctrl+shift+w"]),
    ("reopen-tab", &["ctrl+shift+t"]),
    // Taking back, as backspace does. Every free ctrl+shift letter is
    // taken by the graphics drivers' recorders, and ctrl+shift+j is "Who
    // wrote this?".
    ("timeline", &["ctrl+shift+backspace"]),
    // Every ctrl+shift letter is taken or a recorder's, r among them, so
    // it starts with no key: the race folder's menu and the toast open
    // it, and keys.json can give it one.
    ("compare-race", &[]),
    // d for directory.
    ("new-folder", &["ctrl+shift+d"]),
    // VS Code's ctrl+b, which a terminal tab needs for itself.
    ("toggle-sidebar", &["ctrl+shift+b"]),
    ("mini-window", &["ctrl+shift+f9"]),
    // As Windows Terminal splits a pane, without alt.
    ("split-pane", &["ctrl+shift+\\", "ctrl+|"]),
    // ctrl+f4 closes a document in Windows' own apps.
    ("close-pane", &["ctrl+f4"]),
    // These take word selection from PowerShell inside a tab, which
    // keys.json can give back.
    ("focus-pane-left", &["ctrl+shift+left"]),
    ("focus-pane-right", &["ctrl+shift+right"]),
    ("focus-pane-up", &["ctrl+shift+up"]),
    ("focus-pane-down", &["ctrl+shift+down"]),
    // Every ctrl+shift letter left is a recorder's. f11 makes a window
    // fill the screen in Windows' own apps; with ctrl, since console
    // programs take f11 itself.
    ("zoom-pane", &["ctrl+f11"]),
    // f11 fills the screen in Windows' own apps, but console programs take
    // it bare, so with shift, as shift+f2 notes a tab beside f2's rename.
    // keys.json can add f11 itself.
    ("full-screen", &["shift+f11"]),
    // Every ctrl+shift letter left is a recorder's and ctrl+alt is AltGr,
    // so the workspaces go on f11 and f12 beside zoom-pane's ctrl+f11:
    // ctrl+shift+f11 lists them, ctrl+f12 is the next one and with shift
    // the one before (ctrl+pagedown and ctrl+pageup are the next and
    // previous tab, with shift they move one).
    ("workspaces", &["ctrl+shift+f11"]),
    ("next-workspace", &["ctrl+f12"]),
    ("prev-workspace", &["ctrl+shift+f12"]),
    // f6 goes round the parts of a window in Windows' own apps; with ctrl,
    // as on Linux, since console programs take f6 itself.
    ("focus-controls", &["ctrl+f6"]),
    // Like quick look on a Mac, and pressed again it closes.
    ("show-images", &["ctrl+shift+space"]),
    ("hide-sleeping", &["ctrl+shift+h"]),
    ("show-usage", &["ctrl+shift+u"]),
    ("zoom-in", &["ctrl+=", "ctrl++", "ctrl+shift+="]),
    ("zoom-out", &["ctrl+-"]),
    ("zoom-reset", &["ctrl+0"]),
    // The whole interface: > and <, which grow and shrink text in Office.
    // Both spellings, since > is shift+. on most layouts. No key resets it:
    // ctrl+shift+0 would, but Windows keeps it for switching keyboard
    // layouts, and the stepper in settings goes back to 100%.
    ("interface-bigger", &["ctrl+shift+.", "ctrl+>"]),
    ("interface-smaller", &["ctrl+shift+,", "ctrl+<"]),
    ("interface-reset", &[]),
    // As in the Windows console. ctrl+v too, which claude there leaves
    // alone: it pastes images with alt+v. ctrl+c copies only while text is
    // selected, so it isn't a key here (platform::ctrl_c).
    ("copy", &["ctrl+shift+c", "ctrl+insert"]),
    ("paste", &["ctrl+shift+v", "shift+insert", "ctrl+v"]),
    // On Windows kennel's library key is ctrl+shift+a, a recorder's is
    // ctrl+shift+l and the timeline's ctrl+shift+backspace, so these start
    // with no key; keys.json can give them one.
    ("select-all", &[]),
    ("clear-screen", &[]),
    // ctrl+shift+r is a recorder's too.
    ("reset-terminal", &[]),
    ("line-start", &[]),
    ("line-end", &[]),
    ("word-back", &[]),
    ("word-forward", &[]),
    ("delete-to-line-start", &[]),
    ("find", &["ctrl+shift+f"]),
    // Not alt+c and alt+r, as elsewhere: graphics overlays take alt+r. The
    // bar's field has the keys, not the terminal, so ctrl and a letter is
    // free there, m for match case and r for regex.
    ("find-case", &["ctrl+m"]),
    ("find-regex", &["ctrl+r"]),
    // Every free ctrl+shift letter is taken, e by the recorders, so a
    // key beside l. Both spellings, as for > and <: shift+; is : on most
    // layouts.
    ("hints", &["ctrl+shift+;", "ctrl+:"]),
    ("settings", &["ctrl+,"]),
    ("help", &["f1", "ctrl+shift+/"]),
    ("quit", &["ctrl+shift+q"]),
    // alt+f4 and the title bar close windows.
    ("close-window", &[]),
    ("toggle-worktree", &["ctrl+b"]),
    ("toggle-race", &["ctrl+r"]),
    ("focus-task", &["ctrl+t"]),
    ("more-agents", &["ctrl+m"]),
    ("env-save", &["ctrl+s"]),
    ("library-days", &["ctrl+d"]),
    ("library-folder", &["ctrl+shift+f"]),
    ("library-agent", &["ctrl+j"]),
    // p for period, as on the Mac.
    ("library-span", &["ctrl+p"]),
    // The Mac's shift+cmd+c for the id. Every other ctrl+shift letter is
    // the window's or a recorder's, and ctrl+alt is AltGr, so the path is
    // ctrl+l, as for an address, and the fork ctrl+k, a letter left free.
    ("session-fork", &["ctrl+k"]),
    ("session-copy-id", &["ctrl+shift+c"]),
    ("session-copy-path", &["ctrl+l"]),
    ("copy-receipt", &["m"]),
];

// The Mac's own way: cmd for the app, which a terminal never sends to the
// program in it, and option left to type characters. Not cmd+z (undo),
// cmd+h and cmd+m (hide and minimize) or ctrl with an arrow (Mission
// Control); cmd+k clears, as in Terminal.
const MAC: Table = &[
    ("new-tab", &["cmd+t", "cmd+n"]),
    ("open-session", &["cmd+o"]),
    // l for library. shift+cmd+o, the bigger cmd+o it was first, is what
    // task and note apps take for the whole system, so it is the second
    // key: it still opens the library wherever nothing else took it.
    ("library", &["shift+cmd+l", "shift+cmd+o"]),
    // y for why.
    ("who-wrote", &["cmd+y"]),
    // Beside cmd+y, which says who wrote a line.
    ("copy-answer", &["shift+cmd+y"]),
    // e for editor, with option: cmd+e renames and shift+cmd+e notes the
    // tab, and alt+cmd+o watches it.
    ("open-in-editor", &["alt+cmd+e"]),
    ("quick-switch", &["cmd+p"]),
    ("needs-you", &["cmd+u"]),
    ("inbox", &["cmd+i"]),
    // z as in the z's of a snooze, with option: cmd+z is undo.
    ("snooze-tab", &["alt+cmd+z"]),
    // cmd+a is select all.
    ("queue-message", &["shift+cmd+a"]),
    // cmd+n is a new tab and shift+cmd+n a new folder.
    ("hand-off", &["alt+cmd+n"]),
    // Beside cmd+l, the plan's usage.
    ("switch-account", &["alt+cmd+l"]),
    // v for view, held, as on Linux with cmd for shift. cmd+v pastes.
    ("peek-tab", &["alt+cmd+v"]),
    ("next-tab", &["shift+cmd+]", "ctrl+tab"]),
    ("prev-tab", &["shift+cmd+[", "ctrl+shift+tab"]),
    ("select-tab-1", &["cmd+1"]),
    ("select-tab-2", &["cmd+2"]),
    ("select-tab-3", &["cmd+3"]),
    ("select-tab-4", &["cmd+4"]),
    ("select-tab-5", &["cmd+5"]),
    ("select-tab-6", &["cmd+6"]),
    ("select-tab-7", &["cmd+7"]),
    ("select-tab-8", &["cmd+8"]),
    ("select-tab-9", &["cmd+9"]),
    ("move-tab-down", &["shift+cmd+down"]),
    ("move-tab-up", &["shift+cmd+up"]),
    ("rename-tab", &["cmd+e"]),
    ("note-tab", &["shift+cmd+e"]),
    // o for output, beside cmd+o and shift+cmd+o, which open sessions.
    ("watch-tab", &["alt+cmd+o"]),
    // p for prompt; cmd+p goes to a tab by name.
    ("saved-prompts", &["shift+cmd+p"]),
    // Not cmd+z, which is undo.
    ("sleep-tab", &["alt+cmd+s"]),
    ("sleep-idle", &["alt+shift+cmd+s"]),
    ("wake-tab", &["enter"]),
    ("retry-tab", &["cmd+r"]),
    ("close-tab", &["cmd+w"]),
    ("reopen-tab", &["shift+cmd+t"]),
    // u for undo, as alt+shift+u on Linux. Not cmd+z, which a terminal's
    // programs see as undo for their own text, and cmd+y is "Who wrote
    // this?".
    ("timeline", &["shift+cmd+u"]),
    ("compare-race", &["shift+cmd+r"]),
    ("new-folder", &["shift+cmd+n"]),
    // As in VS Code and Zed.
    ("toggle-sidebar", &["cmd+b"]),
    ("mini-window", &["ctrl+cmd+m"]),
    // cmd for the app, option for the panes' own keys, as editors split.
    ("split-pane", &["cmd+\\"]),
    ("close-pane", &["alt+cmd+w"]),
    ("focus-pane-left", &["alt+cmd+left"]),
    ("focus-pane-right", &["alt+cmd+right"]),
    ("focus-pane-up", &["alt+cmd+up"]),
    ("focus-pane-down", &["alt+cmd+down"]),
    ("zoom-pane", &["shift+cmd+enter"]),
    // The Mac's own key for it, as in every app with a full screen.
    ("full-screen", &["ctrl+cmd+f"]),
    // All three on ctrl+cmd: o for overview (alt+cmd+o watches a tab), and
    // a bracket, as shift+cmd with one is the next and previous tab.
    ("workspaces", &["ctrl+cmd+o"]),
    ("next-workspace", &["ctrl+cmd+]"]),
    ("prev-workspace", &["ctrl+cmd+["]),
    // With cmd, since a terminal's programs take f6 itself, and not
    // ctrl+f6, which the system's keyboard navigation takes.
    ("focus-controls", &["cmd+f6"]),
    ("show-images", &["shift+cmd+i"]),
    ("hide-sleeping", &["shift+cmd+h"]),
    ("show-usage", &["cmd+l"]),
    ("zoom-in", &["cmd+=", "cmd++"]),
    ("zoom-out", &["cmd+-"]),
    ("zoom-reset", &["cmd+0"]),
    // Not alt+cmd, which the system's own zoom takes when it is on.
    ("interface-bigger", &["ctrl+cmd+=", "ctrl+cmd++"]),
    ("interface-smaller", &["ctrl+cmd+-"]),
    ("interface-reset", &["ctrl+cmd+0"]),
    // ctrl+v still reaches claude for pasting images.
    ("copy", &["cmd+c"]),
    ("paste", &["cmd+v"]),
    // As in Terminal and every Mac text field. A terminal never sends cmd
    // to the program, so none of these takes a key from claude, codex or
    // the shell. Option with an arrow types no character, so it moves by
    // words whatever "use option as meta" says.
    ("select-all", &["cmd+a"]),
    ("clear-screen", &["cmd+k"]),
    // As in Terminal.
    ("reset-terminal", &["alt+cmd+r"]),
    ("line-start", &["cmd+left"]),
    ("line-end", &["cmd+right"]),
    ("word-back", &["alt+left"]),
    ("word-forward", &["alt+right"]),
    ("delete-to-line-start", &["cmd+backspace"]),
    ("find", &["cmd+f"]),
    // As in code editors' find on a Mac. Option alone would type a
    // character into the field.
    ("find-case", &["alt+cmd+c"]),
    ("find-regex", &["alt+cmd+r"]),
    // j for jump, as cmd+j is in the library.
    ("hints", &["shift+cmd+j"]),
    ("settings", &["cmd+,"]),
    ("help", &["cmd+/", "cmd+?"]),
    ("quit", &["cmd+q"]),
    ("close-window", &["shift+cmd+w"]),
    // cmd+b is the sidebar, so the worktree switch takes shift.
    ("toggle-worktree", &["shift+cmd+b"]),
    // shift+cmd+r compares a race's lanes.
    ("toggle-race", &["alt+cmd+r"]),
    // cmd+t would open another new tab dialog.
    ("focus-task", &["alt+cmd+t"]),
    // cmd+m minimizes the window.
    ("more-agents", &["shift+cmd+m"]),
    ("env-save", &["cmd+s"]),
    // Option types characters into the library's search field, and cmd+a
    // selects all in it. cmd+f is find everywhere else on a Mac, so
    // narrowing to a project takes shift.
    ("library-days", &["cmd+d"]),
    ("library-folder", &["shift+cmd+f"]),
    ("library-agent", &["cmd+j"]),
    // p for period. cmd+p is going to a tab by name everywhere else.
    ("library-span", &["alt+cmd+p"]),
    // cmd+c copies what is selected in the search field. Finder copies a
    // file's path with option+cmd+c, and the fork is a duplicate that goes
    // its own way.
    ("session-fork", &["shift+cmd+d"]),
    ("session-copy-id", &["shift+cmd+c"]),
    ("session-copy-path", &["alt+cmd+c"]),
    ("copy-receipt", &["m"]),
];

// The keys an entry starts with on a system, as written in the tables.
pub fn defaults(system: System, id: &str) -> &'static [&'static str] {
    let find = |table: Table| table.iter().find(|(i, _)| *i == id).map(|(_, keys)| *keys);
    let found = match system {
        System::Linux => find(LINUX),
        System::Windows => find(WINDOWS),
        System::Mac => find(MAC),
    };
    found.unwrap_or(&[])
}

// The named keys a key can be, as GPUI names them. A key can also be one
// character, or f1 to f24.
const NAMED: [&str; 15] = [
    "enter",
    "tab",
    "space",
    "escape",
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "up",
    "down",
    "left",
    "right",
];

// Other ways to write a named key in keys.json.
const ALIASES: [(&str, &str); 7] = [
    ("esc", "escape"),
    ("return", "enter"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
    ("del", "delete"),
    ("ins", "insert"),
    ("bksp", "backspace"),
];

// One key with its modifiers. `cmd` is the Mac's command key, which is
// super on Linux and the Windows key on Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
    // Lowercase: "k", "/", "enter", "pageup", "f5".
    pub name: String,
}

impl Key {
    // kennel's spelling: modifiers and a key between plusses, any case and
    // order, "ctrl++" for the plus key. `mod` is cmd on the Mac and ctrl
    // elsewhere, so one keys.json can serve both.
    pub fn parse(text: &str, system: System) -> Result<Key, String> {
        let lower = text.trim().to_lowercase();
        let (mods, name) = match lower.strip_suffix("++") {
            Some(mods) => (mods, "+"),
            None if lower == "+" => ("", "+"),
            None => match lower.rsplit_once('+') {
                Some((mods, name)) => (mods, name),
                None => ("", lower.as_str()),
            },
        };
        let mut key = Key {
            ctrl: false,
            alt: false,
            shift: false,
            cmd: false,
            name: String::new(),
        };
        let parts = if mods.is_empty() {
            Vec::new()
        } else {
            mods.split('+').collect()
        };
        for part in parts {
            match part.trim() {
                "ctrl" | "control" => key.ctrl = true,
                "alt" | "option" | "opt" => key.alt = true,
                "shift" => key.shift = true,
                "cmd" | "command" | "super" | "win" => key.cmd = true,
                "mod" if system == System::Mac => key.cmd = true,
                "mod" => key.ctrl = true,
                "" => return Err(format!("\"{text}\" has a plus too many")),
                other => {
                    return Err(format!(
                        "{other} in \"{text}\" is not a modifier: ctrl, alt, shift, cmd or mod"
                    ));
                }
            }
        }
        let name = name.trim();
        let name = ALIASES
            .iter()
            .find(|(alias, _)| *alias == name)
            .map_or(name, |(_, named)| named);
        if name.is_empty() {
            return Err(format!("\"{text}\" names no key"));
        }
        let modifier = [
            "ctrl", "control", "alt", "option", "opt", "shift", "cmd", "command", "super", "win",
            "mod",
        ];
        if modifier.contains(&name) {
            return Err(format!("\"{text}\" names no key after {name}"));
        }
        if !(name.chars().count() == 1 || NAMED.contains(&name) || function_key(name).is_some()) {
            return Err(format!("{name} in \"{text}\" is not a key kennel knows"));
        }
        key.name = name.to_string();
        Ok(key)
    }

    // The way keys.json and kennel's own tables write it, with the
    // modifiers always in the same order: the same key reads the same.
    pub fn spelling(&self) -> String {
        let mut parts = self.modifiers(["ctrl", "alt", "shift", "cmd"]);
        parts.push(&self.name);
        parts.join("+")
    }

    // GPUI's spelling, for a KeyBinding. A Mac reports shift with any
    // character but a letter as the shifted character without shift (⇧⌘]
    // arrives as cmd-}), and GPUI matches a binding's key and modifiers
    // exactly, so there the binding is spelled that way too, as Zed's own
    // macOS keymap does. The label still reads ⇧⌘].
    fn gpui(&self, system: System) -> String {
        let mut chars = self.name.chars();
        let one_char = chars.next().filter(|_| chars.next().is_none());
        let shift_dropped = system == System::Mac
            && self.shift
            && one_char.is_some_and(|c| !c.is_ascii_lowercase());
        let mut parts = self.modifiers(["ctrl", "alt", "shift", "cmd"]);
        let name = if shift_dropped {
            parts.retain(|part| *part != "shift");
            us_shifted(&self.name).unwrap_or(&self.name)
        } else {
            &self.name
        };
        parts.push(name);
        parts.join("-")
    }

    // How the key is shown on a system. Linux and Windows write keys as
    // their own guides do, words with a capital between plusses
    // (Alt+Shift+K, Ctrl+Esc); the Mac writes them as its menus do, ⌃⌥⇧⌘ in
    // that order and the key after (⇧⌘T). Arrows stay words: a keycap draws
    // them, never a glyph. keys.json keeps its own lowercase spelling.
    pub fn label(&self, system: System) -> String {
        match system {
            System::Linux | System::Windows => {
                let cmd = if system == System::Linux {
                    "Super"
                } else {
                    "Win"
                };
                let mut parts = self.modifiers(["Ctrl", "Alt", "Shift", cmd]);
                let name = key_word(&self.name);
                parts.push(&name);
                parts.join("+")
            }
            System::Mac => {
                let mods: String = self.modifiers(["⌃", "⌥", "⇧", "⌘"]).concat();
                let name = match self.name.as_str() {
                    "enter" => "↩".to_string(),
                    "tab" => "⇥".to_string(),
                    "escape" => "⎋".to_string(),
                    "backspace" => "⌫".to_string(),
                    "delete" => "⌦".to_string(),
                    name => key_word(name),
                };
                // A word after the glyphs reads as one: ⇧⌘ Down.
                if name.chars().count() > 1 && !mods.is_empty() && !self.is_function_key() {
                    format!("{mods} {name}")
                } else {
                    format!("{mods}{name}")
                }
            }
        }
    }

    // The modifiers held, named from `names` in ctrl, alt, shift, cmd order.
    fn modifiers<'a>(&self, names: [&'a str; 4]) -> Vec<&'a str> {
        [self.ctrl, self.alt, self.shift, self.cmd]
            .into_iter()
            .zip(names)
            .filter_map(|(held, name)| held.then_some(name))
            .collect()
    }

    pub fn is_function_key(&self) -> bool {
        function_key(&self.name).is_some()
    }

    // The key GPUI reported a press as, for the settings page's key
    // changer: None for a key kennel has no name for. A Mac reports ⇧⌘] as
    // cmd-}, so there a shifted character goes back to shift and its own
    // key, the way kennel writes it and `gpui` binds it.
    pub fn pressed(
        ctrl: bool,
        alt: bool,
        shift: bool,
        cmd: bool,
        name: &str,
        system: System,
    ) -> Option<Key> {
        let mut key = Key {
            ctrl,
            alt,
            shift,
            cmd,
            name: name.to_lowercase(),
        };
        if system == System::Mac
            && !key.shift
            && let Some(plain) = us_unshifted(&key.name)
        {
            key.shift = true;
            key.name = plain.to_string();
        }
        Key::parse(&key.spelling(), system).ok()
    }
}

// What GPUI names a modifier pressed and let go alone. The key changer waits
// on through those for the key that comes with them.
pub const MODIFIER_TAPS: [&str; 5] = ["shift", "control", "alt", "platform", "function"];

// The Mac's modifier glyphs in label order, and the words they are found by.
const MAC_MODIFIERS: [(char, &[&str]); 4] = [
    ('⌃', &["ctrl", "control"]),
    ('⌥', &["option", "alt"]),
    ('⇧', &["shift"]),
    ('⌘', &["cmd", "command"]),
];

// The parts of a key's label, as a keycap draws them: "Alt+Shift+K" is Alt,
// Shift and K, and "Ctrl++" Ctrl and +. A Mac label keeps its glyphs
// together, as its menus do: "⇧⌘T" is ⇧⌘ and T, "⇧⌘ Down" ⇧⌘ and Down,
// and "⌘+" ⌘ and +.
pub fn label_parts(label: &str) -> Vec<&str> {
    let glyphs = label
        .char_indices()
        .take_while(|(_, c)| MAC_MODIFIERS.iter().any(|(glyph, _)| glyph == c))
        .last()
        .map(|(at, c)| at + c.len_utf8());
    if let Some(end) = glyphs {
        let key = label[end..].trim();
        return [&label[..end], key]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
    }
    match label.strip_suffix("++") {
        Some(rest) if !rest.is_empty() => {
            let mut parts: Vec<&str> = rest.split('+').collect();
            parts.push("+");
            parts
        }
        _ => label.split('+').filter(|part| !part.is_empty()).collect(),
    }
}

// The words a label is searched by, lowercase: its parts, with the Mac's
// glyphs read as the modifiers' names, so "cmd" finds ⌘.
pub fn label_words(label: &str) -> Vec<String> {
    let mut words = Vec::new();
    for part in label_parts(label) {
        let names: Vec<&str> = part
            .chars()
            .filter_map(|c| MAC_MODIFIERS.iter().find(|(glyph, _)| *glyph == c))
            .flat_map(|(_, names)| names.iter().copied())
            .collect();
        if names.is_empty() {
            words.push(part.to_lowercase());
        } else {
            words.extend(names.into_iter().map(String::from));
        }
    }
    words
}

// The character shift types on a US keyboard's key, for a key that is one
// character other than a letter: "]" gives "}". None for a letter, a named
// key, or a character no US key types unshifted.
fn us_shifted(name: &str) -> Option<&'static str> {
    US_SHIFTED
        .iter()
        .find(|(plain, _)| *plain == name)
        .map(|(_, shifted)| *shifted)
}

const US_SHIFTED: [(&str, &str); 21] = [
    ("1", "!"),
    ("2", "@"),
    ("3", "#"),
    ("4", "$"),
    ("5", "%"),
    ("6", "^"),
    ("7", "&"),
    ("8", "*"),
    ("9", "("),
    ("0", ")"),
    ("-", "_"),
    ("=", "+"),
    ("[", "{"),
    ("]", "}"),
    ("\\", "|"),
    (";", ":"),
    ("'", "\""),
    (",", "<"),
    (".", ">"),
    ("/", "?"),
    ("`", "~"),
];

// The other way: "}" was typed with shift and "]".
fn us_unshifted(name: &str) -> Option<&'static str> {
    US_SHIFTED
        .iter()
        .find(|(_, shifted)| *shifted == name)
        .map(|(plain, _)| *plain)
}

// f1 to f24, as a number.
// A key's name as a label writes it: a capital first (Enter, PgUp, F5), a
// letter as a capital, any other character as it is.
fn key_word(name: &str) -> String {
    match name {
        "pageup" => "PgUp".to_string(),
        "pagedown" => "PgDn".to_string(),
        "escape" => "Esc".to_string(),
        name if function_key(name).is_some() || name.chars().count() == 1 => name.to_uppercase(),
        name => {
            let mut chars = name.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
    }
}

fn function_key(name: &str) -> Option<u8> {
    let n: u8 = name.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then_some(n)
}

// The keys as they are now, ENTRIES' in ENTRIES' order.
struct Live {
    system: System,
    keys: Vec<Vec<Key>>,
    // What `bind` gave GPUI: keystroke, context and action name, so the
    // next `bind` can take exactly that back.
    bound: Vec<(String, &'static str, &'static str)>,
    // keys.json, and when it was last changed as of reading it: None for
    // no file.
    file: Option<PathBuf>,
    stamp: Option<SystemTime>,
    // What reading it at start found wrong, until the window shows it.
    problems: Vec<Problem>,
}

impl Live {
    fn new(system: System) -> Live {
        Live {
            system,
            keys: default_keys(system),
            bound: Vec::new(),
            file: None,
            stamp: None,
            problems: Vec::new(),
        }
    }

    // Reads keys.json as it is now.
    fn read(&mut self) -> Vec<Problem> {
        let Some(file) = &self.file else {
            return Vec::new();
        };
        self.stamp = stamp(file);
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                self.keys = default_keys(self.system);
                return Vec::new();
            }
            Err(err) => {
                self.keys = default_keys(self.system);
                return vec![Problem {
                    error: true,
                    text: format!("Couldn't read {}: {err}", keymap_file::FILE),
                }];
            }
        };
        let (keys, problems) = keymap_file::read(&text, self.system);
        self.keys = keys;
        problems
    }
}

fn stamp(file: &Path) -> Option<SystemTime> {
    fs::metadata(file).and_then(|m| m.modified()).ok()
}

// Reads keys.json from the state folder at start, before `bind`. What it
// finds wrong waits for the window, through `take_problems`.
pub fn load(state_dir: &Path) {
    LIVE.with_borrow_mut(|live| {
        live.file = Some(state_dir.join(keymap_file::FILE));
        live.problems = live.read();
    });
}

pub fn take_problems() -> Vec<Problem> {
    LIVE.with_borrow_mut(|live| std::mem::take(&mut live.problems))
}

// Where keys.json is, or would be.
pub fn file() -> Option<PathBuf> {
    LIVE.with_borrow(|live| live.file.clone())
}

// What reading keys.json again changed.
pub struct Reread {
    // The ids whose keys are not their defaults now.
    pub changed: Vec<&'static str>,
    pub problems: Vec<Problem>,
}

// Reads keys.json again if it changed since it was last read, and binds
// what it says. No watcher and no timer: the window calls this when it
// comes to the front and when settings opens, and a file that hasn't
// changed costs one stat.
pub fn reread(cx: &mut App) -> Option<Reread> {
    let reread = LIVE.with_borrow_mut(|live| {
        let file = live.file.as_ref()?;
        if stamp(file) == live.stamp {
            return None;
        }
        let problems = live.read();
        let defaults = default_keys(live.system);
        let changed = ENTRIES
            .iter()
            .zip(live.keys.iter().zip(&defaults))
            .filter(|(_, (now, default))| now != default)
            .map(|(entry, _)| entry.id)
            .collect();
        Some(Reread { changed, problems })
    })?;
    bind(cx);
    Some(reread)
}

// ENTRIES' default keys on a system, parsed.
pub fn default_keys(system: System) -> Vec<Vec<Key>> {
    ENTRIES
        .iter()
        .map(|entry| {
            defaults(system, entry.id)
                .iter()
                .filter_map(|text| Key::parse(text, system).ok())
                .collect()
        })
        .collect()
}

thread_local! {
    // GPUI runs on one thread, and the keys are read wherever something is
    // drawn, so they live here rather than in a GPUI global every caller
    // would need the App for.
    static LIVE: RefCell<Live> = RefCell::new(Live::new(LIVE_SYSTEM));
}

// Tests read Linux's keys on every system, so the labels they expect are the
// same wherever they run; each system's own defaults have tests of their own.
#[cfg(not(test))]
const LIVE_SYSTEM: System = crate::platform::SYSTEM;
#[cfg(test)]
const LIVE_SYSTEM: System = System::Linux;

// Whose keys these are: the system's, or Linux's in tests.
pub fn system() -> System {
    LIVE.with_borrow(|live| live.system)
}

// Gives `id` these keys, as keys.json would, for a test on this thread.
#[cfg(test)]
pub fn set_for_test(id: &str, texts: &[&str]) {
    LIVE.with_borrow_mut(|live| {
        let system = live.system;
        live.keys[index(id).expect("an entry")] = texts
            .iter()
            .map(|text| Key::parse(text, system).expect("a key"))
            .collect();
    });
}

pub fn index(id: &str) -> Option<usize> {
    ENTRIES.iter().position(|entry| entry.id == id)
}

// An id the code names must be one of ENTRIES'; a typo is caught the first
// time a debug build draws it.
fn known(id: &str) -> Option<usize> {
    let found = index(id);
    debug_assert!(found.is_some(), "no key entry named {id}");
    found
}

// The labels of the keys `id` has now, the main one first.
pub fn shown(id: &str) -> Vec<String> {
    let Some(i) = known(id) else {
        return Vec::new();
    };
    LIVE.with_borrow(|live| {
        live.keys[i]
            .iter()
            .map(|key| key.label(live.system))
            .collect()
    })
}

// Whether `keystroke` is one of the keys `id` has now, for a surface that
// hears keys ahead of the bindings (ui/glance.rs).
pub fn is(id: &str, keystroke: &gpui_kit::Keystroke) -> bool {
    let m = keystroke.modifiers;
    let system = crate::platform::SYSTEM;
    let Some(key) = Key::pressed(
        m.control,
        m.alt,
        m.shift,
        m.platform,
        &keystroke.key,
        system,
    ) else {
        return false;
    };
    let Some(at) = index(id) else {
        return false;
    };
    now().get(at).is_some_and(|keys| keys.contains(&key))
}

// A key a surface binds itself (enter, tab, esc: see the top of this file),
// as the system writes keys: ↩ and ⇥ on a Mac, Enter and Tab elsewhere.
pub fn fixed(spelling: &str) -> String {
    fixed_on(spelling, system())
}

fn fixed_on(spelling: &str, system: System) -> String {
    Key::parse(spelling, system).map_or_else(|_| spelling.to_string(), |key| key.label(system))
}

// The main key of `id`, for tooltips, buttons and hints, or None when it
// has none.
pub fn first(id: &str) -> Option<String> {
    shown(id).into_iter().next()
}

// The last key of `id`, for a hint that names the key other apps use when
// kennel lists its own first: quit's ctrl+shift+q after alt+q.
pub fn last(id: &str) -> Option<String> {
    shown(id).pop()
}

// The main key of `id`, or nothing: a keycap given nothing draws nothing.
pub fn key(id: &str) -> String {
    first(id).unwrap_or_default()
}

// The keys that jump to tabs one to nine: ctrl+1–9 while they go together,
// as they do unless keys.json pulls them apart.
pub fn tab_numbers() -> Vec<String> {
    numbers(9)
}

// The same for the first `count` of them: the new tab dialog's tiles take
// the keys for tabs one to four.
pub fn numbers(count: usize) -> Vec<String> {
    let mains: Vec<Option<String>> = (1..=count)
        .map(|n| first(&format!("select-tab-{n}")))
        .collect();
    number_ranges(&mains)
}

// Tab one to nine's main keys, with the numbers in a row that share the rest
// of their key written as a range: ctrl+1–2, alt+3, ctrl+4–9. Nine keycaps
// would not fit beside the words on the key sheet.
fn number_ranges(mains: &[Option<String>]) -> Vec<String> {
    // The rest of the key, and the first and last number of the range.
    let mut run: Option<(&str, usize, usize)> = None;
    let mut out = Vec::new();
    let flush = |run: &mut Option<(&str, usize, usize)>, out: &mut Vec<String>| {
        if let Some((prefix, from, to)) = run.take() {
            out.push(if from == to {
                format!("{prefix}{from}")
            } else {
                format!("{prefix}{from}–{to}")
            });
        }
    };
    for (n, main) in (1..).zip(mains) {
        let Some(main) = main else {
            flush(&mut run, &mut out);
            continue;
        };
        match main.strip_suffix(&n.to_string()) {
            Some(prefix) => match &mut run {
                Some((same, _, to)) if *same == prefix && *to + 1 == n => *to = n,
                _ => {
                    flush(&mut run, &mut out);
                    run = Some((prefix, n, n));
                }
            },
            None => {
                flush(&mut run, &mut out);
                out.push(main.clone());
            }
        }
    }
    flush(&mut run, &mut out);
    out
}

// A toast's words, then the key that does something about it: "closed api.
// ctrl+shift+t reopens it". With no key for that, only the words.
pub fn with_key(said: &str, id: &str, does: &str) -> String {
    match first(id) {
        Some(key) => format!("{said}. {key} {does}"),
        None => said.to_string(),
    }
}

// `text` with each {id} in it written as that action's main key: "{zoom-in}
// bigger" reads "ctrl+= bigger". A clause in square brackets goes whole
// when an {id} in it has no key, so "[{hide-sleeping}. ]The tab you're on
// always shows" never reads "no key. The tab…", and a comma left at either
// end goes with it. A bare {id} with no key reads "no key". Braces and
// brackets around anything else stay as they are.
pub fn fill(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&fill_ids(&rest[..open]));
        let after = &rest[open + 1..];
        let clause = after
            .find(']')
            .map(|close| (&after[..close], &after[close + 1..]))
            .filter(|(inside, _)| !ids_in(inside).is_empty());
        match clause {
            Some((inside, tail)) => {
                if ids_in(inside).iter().all(|id| first(id).is_some()) {
                    out.push_str(&fill_ids(inside));
                }
                rest = tail;
            }
            None => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(&fill_ids(rest));
    out.trim_start_matches([',', ' '])
        .trim_end_matches([',', ' '])
        .to_string()
}

// `text` with each {id} written as its main key, or "no key".
fn fill_ids(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after
            .find('}')
            .filter(|&close| index(&after[..close]).is_some())
        {
            Some(close) => {
                out.push_str(&first(&after[..close]).unwrap_or_else(|| "no key".into()));
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

// The ids written {id} in `text`.
fn ids_in(text: &str) -> Vec<&str> {
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        if let Some(close) = rest.find('}')
            && index(&rest[..close]).is_some()
        {
            ids.push(&rest[..close]);
            rest = &rest[close + 1..];
        }
    }
    ids
}

// What a key of `id` runs.
pub fn action(id: &str) -> Option<&'static dyn Action> {
    known(id).map(|i| ENTRIES[i].binds[0].1)
}

// The keys as they are now, ENTRIES' in ENTRIES' order, for the settings
// page to change.
pub fn now() -> Vec<Vec<Key>> {
    LIVE.with_borrow(|live| live.keys.clone())
}

// The other entries that have `key` in `keys` and can be live where entry
// `at` is, so the key can't be both theirs and its.
pub fn owners(keys: &[Vec<Key>], at: usize, key: &Key) -> Vec<usize> {
    (0..ENTRIES.len())
        .filter(|&other| {
            other != at
                && keymap_file::meets(&ENTRIES[at], &ENTRIES[other])
                && keys[other].contains(key)
        })
        .collect()
}

// `keys` with `key` as entry `at`'s only key. Every other entry that had it
// gives it up; with `swap`, each takes `at`'s old keys in its place, those
// it can have.
pub fn given(keys: &[Vec<Key>], at: usize, key: &Key, swap: bool, system: System) -> Vec<Vec<Key>> {
    let old = keys[at].clone();
    let mut after = keys.to_vec();
    after[at] = vec![key.clone()];
    for other in owners(keys, at, key) {
        let place = after[other].iter().position(|k| k == key).unwrap_or(0);
        after[other].retain(|k| k != key);
        if !swap {
            continue;
        }
        let entry = &ENTRIES[other];
        let fits: Vec<Key> = old
            .iter()
            .filter(|k| keymap_file::check(k, entry.id, entry, system).is_ok())
            .filter(|k| !after[other].contains(k) && owners(&after, other, k).is_empty())
            .cloned()
            .collect();
        for (n, k) in fits.into_iter().enumerate() {
            after[other].insert(place + n, k);
        }
    }
    after
}

// `keys` with entry `at` back on its own keys, taken from any other entry
// that has them now. One that loses a key that way gets back those of its
// own that are free again, so undoing a swap undoes both sides of it.
pub fn reset(keys: &[Vec<Key>], at: usize, system: System) -> Vec<Vec<Key>> {
    let defaults = default_keys(system);
    let mut after = keys.to_vec();
    after[at] = defaults[at].clone();
    let mut losers = Vec::new();
    for key in after[at].clone() {
        for other in owners(&after, at, &key) {
            after[other].retain(|k| *k != key);
            losers.push(other);
        }
    }
    for other in losers {
        for key in &defaults[other] {
            if !after[other].contains(key) && owners(&after, other, key).is_empty() {
                after[other].push(key.clone());
            }
        }
    }
    after
}

// Gives every entry the keys in `after`, writes them to keys.json and binds
// them, so the key sheet, keycaps and tooltips show them at once. What the
// file says by hand stays, but for the entries that changed.
pub fn save(after: Vec<Vec<Key>>, cx: &mut App) -> Result<(), String> {
    let (file, before, system, read_at) = LIVE.with_borrow(|live| {
        (
            live.file.clone(),
            live.keys.clone(),
            live.system,
            live.stamp,
        )
    });
    let file = file.ok_or_else(|| {
        format!(
            "kennel has no state folder to keep {} in",
            keymap_file::FILE
        )
    })?;
    // Changed by hand since kennel read it: what kennel would write could
    // undo that, so it reads the file again first.
    if stamp(&file) != read_at {
        return Err(format!(
            "{} changed since kennel read it. Press the key again",
            keymap_file::FILE
        ));
    }
    let old = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(format!("Couldn't read {}: {err}", keymap_file::FILE)),
    };
    let text = keymap_file::write(&old, &before, &after, system)?;
    write_file(&file, &text)
        .map_err(|err| format!("Couldn't save {}: {err}", keymap_file::FILE))?;
    LIVE.with_borrow_mut(|live| {
        live.keys = after;
        live.stamp = stamp(&file);
    });
    bind(cx);
    Ok(())
}

// Whole or not at all: a kennel stopped halfway leaves the old file.
fn write_file(file: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        kennel::state::make_dir(dir)?;
    }
    kennel::state::write_whole(file, text.as_bytes())
}

// Hands GPUI the keys as they are now, in place of what the last call
// handed it. GPUI cannot remove a binding, so each one handed before is
// unbound, and the new ones, added after, win over those.
//
// The keystrokes go through the system's keyboard mapper, as Zed's keymap
// does: on Windows it turns shift and a key into the shifted character
// (ctrl+shift+= into ctrl-+), the way Windows reports it. On Linux it
// changes nothing, and on the Mac `Key::gpui` has already done that.
pub fn bind(cx: &mut App) {
    let mapper = cx.keyboard_mapper().clone();
    let (unbind, bindings, bound) = LIVE.with_borrow(|live| {
        let unbind: Vec<KeyBinding> = live
            .bound
            .iter()
            .filter_map(|(keystroke, context, name)| {
                load_binding(
                    keystroke,
                    Box::new(Unbind((*name).into())),
                    context,
                    mapper.as_ref(),
                )
            })
            .collect();
        let (bindings, bound) = bindings_for(&live.keys, live.system, mapper.as_ref());
        (unbind, bindings, bound)
    });
    cx.bind_keys(unbind);
    cx.bind_keys(bindings);
    LIVE.with_borrow_mut(|live| live.bound = bound);
}

type Bound = Vec<(String, &'static str, &'static str)>;

fn load_binding(
    keystroke: &str,
    action: Box<dyn Action>,
    context: &str,
    mapper: &dyn PlatformKeyboardMapper,
) -> Option<KeyBinding> {
    let predicate =
        KeyBindingContextPredicate::parse(context).expect("key contexts are plain names");
    KeyBinding::load(
        keystroke,
        action,
        Some(Rc::new(predicate)),
        false,
        None,
        mapper,
    )
    .ok()
}

// The bindings `keys` (one list per entry of ENTRIES) make, and what each
// bound, so they can be taken back. The tests build a keymap from it too.
pub(crate) fn bindings_for(
    keys: &[Vec<Key>],
    system: System,
    mapper: &dyn PlatformKeyboardMapper,
) -> (Vec<KeyBinding>, Bound) {
    let mut bindings = Vec::new();
    let mut bound = Vec::new();
    for (entry, keys) in ENTRIES.iter().zip(keys) {
        for key in keys {
            for &(context, action) in entry.binds {
                let keystroke = key.gpui(system);
                if let Some(binding) =
                    load_binding(&keystroke, action.boxed_clone(), context, mapper)
                {
                    bindings.push(binding);
                    bound.push((keystroke, context, action.name()));
                }
            }
        }
    }
    (bindings, bound)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEMS: [System; 3] = [System::Linux, System::Mac, System::Windows];

    // The keys a surface binds itself, in a footer's keycaps: the Mac's
    // glyphs there, the words elsewhere.
    #[test]
    fn fixed_keys_are_written_as_each_system_writes_them() {
        for (system, enter, tab, back) in [
            (System::Linux, "Enter", "Tab", "Shift+Tab"),
            (System::Windows, "Enter", "Tab", "Shift+Tab"),
            (System::Mac, "↩", "⇥", "⇧⇥"),
        ] {
            assert_eq!(fixed_on("enter", system), enter, "{system:?}");
            assert_eq!(fixed_on("tab", system), tab, "{system:?}");
            assert_eq!(fixed_on("shift+tab", system), back, "{system:?}");
        }
    }

    #[test]
    fn no_keys_json_is_said_nothing_about_and_an_empty_one_is() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join(keymap_file::FILE);
        let mut live = Live::new(System::Linux);
        live.file = Some(file.clone());
        assert_eq!(live.read(), Vec::new());
        fs::write(&file, "").unwrap();
        let problems = live.read();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].text.contains("empty"), "{problems:?}");
        assert_eq!(live.keys, default_keys(System::Linux));
    }

    // A Windows editor may put a byte order mark first.
    #[test]
    fn a_keys_json_with_a_byte_order_mark_reads_as_written() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join(keymap_file::FILE);
        let text = r#"{"keys": {"new-tab": "ctrl+shift+y"}}"#;
        fs::write(&file, format!("\u{feff}{text}")).unwrap();
        let mut live = Live::new(System::Linux);
        live.file = Some(file);
        assert_eq!(live.read(), Vec::new());
        assert_eq!(live.keys, keymap_file::read(text, System::Linux).0);
        assert_ne!(live.keys, default_keys(System::Linux));
    }

    #[test]
    fn every_table_names_only_entries_and_parses() {
        for table in [LINUX, WINDOWS, MAC] {
            for (id, keys) in table {
                assert!(index(id).is_some(), "{id} is not an entry");
                for key in *keys {
                    for system in SYSTEMS {
                        Key::parse(key, system).unwrap_or_else(|e| panic!("{e}"));
                    }
                }
            }
        }
    }

    #[test]
    fn every_system_says_something_for_every_entry() {
        for entry in ENTRIES {
            assert!(!entry.name.is_empty(), "{} has no name", entry.id);
            for table in [LINUX, WINDOWS, MAC] {
                assert!(
                    table.iter().any(|(id, _)| *id == entry.id),
                    "{} has no row",
                    entry.id
                );
            }
        }
        let ids: Vec<&str> = ENTRIES.iter().map(|e| e.id).collect();
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(ids.len(), unique.len(), "an id is there twice");
    }

    // The keys kennel bound before there was a registry, in GPUI's
    // spelling, as (context, keystroke, action).
    #[test]
    fn linux_keeps_the_keys_it_always_had() {
        let mut bound: Vec<String> = Vec::new();
        for (entry, keys) in ENTRIES.iter().zip(default_keys(System::Linux)) {
            for key in keys {
                for (context, action) in entry.binds {
                    let keystroke = key.gpui(System::Linux);
                    bound.push(format!("{context} {keystroke} {}", action.name()));
                }
            }
        }
        bound.sort();
        let mut before = [
            "Kennel alt-n kennel::NewTab",
            "Kennel alt-g kennel::OpenSession",
            "Kennel alt-j kennel::NextTab",
            "Kennel alt-k kennel::PrevTab",
            "Kennel alt-shift-j kennel::MoveTabDown",
            "Kennel alt-shift-k kennel::MoveTabUp",
            "Kennel alt-shift-l kennel::SwitchAccount",
            "Kennel alt-shift-u kennel::ShowTimeline",
            "Kennel alt-e kennel::RenameTab",
            "Kennel alt-z kennel::SleepTab",
            "Kennel alt-shift-z kennel::SleepIdle",
            "Kennel alt-w kennel::CloseTab",
            "Kennel alt-s kennel::ToggleSidebar",
            "Kennel alt-shift-enter kennel::ToggleFullScreen",
            "Kennel alt-shift-m kennel::ToggleMini",
            "Mini alt-shift-m kennel::ToggleMini",
            "Kennel ctrl-f6 kennel::FocusControls",
            "Kennel alt-shift-h kennel::HideSleeping",
            "Kennel alt-/ kennel::Help",
            "Kennel alt-shift-/ kennel::Help",
            "Kennel alt-? kennel::Help",
            "Kennel alt-q kennel::Quit",
            "Kennel ctrl-shift-q kennel::Quit",
            "Kennel alt-u kennel::NeedsYou",
            "Kennel ctrl-shift-t kennel::ReopenTab",
            "Kennel alt-l kennel::ShowUsage",
            "Kennel alt-shift-i quicklook::LookAtImages",
            "Kennel ctrl-shift-p kennel::OpenSession",
            "Kennel ctrl-shift-k kennel::QuickSwitch",
            "Kennel ctrl-tab kennel::NextTab",
            "Kennel ctrl-shift-tab kennel::PrevTab",
            "Kennel ctrl-shift-w kennel::CloseTab",
            "Kennel ctrl-shift-n kennel::NewFolder",
            "Kennel ctrl-, kennel::Settings",
            "Kennel ctrl-= kennel::ZoomIn",
            "Kennel ctrl-+ kennel::ZoomIn",
            "Kennel ctrl-shift-= kennel::ZoomIn",
            "Kennel ctrl-- kennel::ZoomOut",
            "Kennel ctrl-0 kennel::ZoomReset",
            "Kennel alt-= kennel::InterfaceBigger",
            "Kennel alt-+ kennel::InterfaceBigger",
            "Kennel alt-shift-= kennel::InterfaceBigger",
            "Kennel alt-- kennel::InterfaceSmaller",
            "Kennel alt-0 kennel::InterfaceReset",
            "Kennel alt-i kennel::ShowInbox",
            "Kennel alt-shift-s kennel::SnoozeTab",
            "Kennel alt-shift-e kennel::NoteTab",
            "Kennel alt-shift-o kennel::WatchTab",
            "Kennel alt-shift-t kennel::SavedPrompts",
            "Kennel alt-a kennel::QueueMessage",
            "Kennel alt-shift-d kennel::OpenInEditor",
            "Kennel alt-shift-n kennel::HandOffSession",
            "Kennel alt-shift-v kennel::PeekTab",
            "Library alt-shift-n kennel::HandOffSession",
            "Kennel alt-shift-g kennel::OpenLibrary",
            "Kennel alt-shift-y kennel::WhoWrote",
            "Kennel alt-shift-a kennel::CopyAnswer",
            "Library alt-d library::ByDay",
            "Library alt-f library::ThisFolder",
            "Library alt-c library::NextAgent",
            "Library alt-p library::NextSpan",
            "Picker alt-shift-b session::ForkSession",
            "Library alt-shift-b session::ForkSession",
            "Picker alt-shift-c session::CopySessionId",
            "Library alt-shift-c session::CopySessionId",
            "Picker alt-shift-p session::CopyTranscriptPath",
            "Library alt-shift-p session::CopyTranscriptPath",
            "Card enter kennel::WakeTab",
            "TabList enter kennel::WakeTab",
            "Card alt-r kennel::RetryTab",
            "NewTab alt-b overlay::ToggleWorktree",
            "NewTab alt-r overlay::ToggleRace",
            "Kennel alt-shift-r kennel::CompareRace",
            "NewTab alt-m overlay::MoreAgents",
            "NewTab alt-t overlay::FocusTask",
            "Env ctrl-s overlay::Submit",
            "Terminal ctrl-shift-c terminal::CopySelection",
            "Terminal ctrl-shift-v terminal::Paste",
            "Terminal shift-insert terminal::Paste",
            "Terminal ctrl-shift-a terminal::SelectAll",
            "Terminal ctrl-shift-l terminal::ClearScreen",
            "Terminal ctrl-shift-r terminal::ResetTerminal",
            "Terminal ctrl-shift-backspace terminal::DeleteToLineStart",
            "Terminal ctrl-shift-f terminal::OpenFind",
            "Find alt-c terminal::ToggleFindCase",
            "Find alt-r terminal::ToggleFindRegex",
            "Find ctrl-shift-f terminal::OpenFind",
            "Terminal alt-h terminal::ShowHints",
            "QuickLook alt-shift-i quicklook::CloseLook",
            "Inbox m receipt::CopyReceipt",
            "Timeline m receipt::CopyReceipt",
            "Race m receipt::CopyReceipt",
            "Kennel alt-shift-space workspaces::ShowWorkspaces",
            "Spaces alt-shift-space workspaces::ShowWorkspaces",
            "Kennel alt-shift-pagedown workspaces::NextWorkspace",
            "Kennel alt-shift-pageup workspaces::PrevWorkspace",
            "Kennel ctrl-shift-\\ pane::SplitPane",
            "Kennel ctrl-| pane::SplitPane",
            "Kennel alt-shift-w pane::ClosePane",
            "Kennel alt-shift-left pane::FocusPaneLeft",
            "Kennel alt-shift-right pane::FocusPaneRight",
            "Kennel alt-shift-up pane::FocusPaneUp",
            "Kennel alt-shift-down pane::FocusPaneDown",
            "Kennel alt-shift-f pane::ZoomPane",
        ]
        .map(String::from)
        .to_vec();
        before.extend((1..=9).map(|n| format!("Kennel ctrl-{n} kennel::SelectTab")));
        before.sort();
        assert_eq!(bound, before);
    }

    // Two actions bound in one place on the same key leave one of them
    // dead, so no default does that, on any system. A branch that gives a
    // key away twice fails here when it meets main.
    #[test]
    fn no_two_actions_share_a_default_key_in_one_context() {
        for system in SYSTEMS {
            let mut owner: std::collections::HashMap<(&str, String), &str> = Default::default();
            for (entry, keys) in ENTRIES.iter().zip(default_keys(system)) {
                for key in &keys {
                    for &(context, _) in entry.binds {
                        let at = (context, key.gpui(system));
                        let first = *owner.entry(at).or_insert(entry.id);
                        assert_eq!(
                            first,
                            entry.id,
                            "{system:?}: {} in {context} is {first}'s and {}'s",
                            key.spelling(),
                            entry.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn keys_are_read_in_any_case_and_order() {
        let linux = System::Linux;
        let key = Key::parse("Shift+Ctrl+K", linux).unwrap();
        assert_eq!(key.spelling(), "ctrl+shift+k");
        assert_eq!(key.gpui(linux), "ctrl-shift-k");
        let gpui = |text| Key::parse(text, linux).unwrap().gpui(linux);
        assert_eq!(gpui("ctrl++"), "ctrl-+");
        assert_eq!(gpui("ctrl+-"), "ctrl--");
        assert_eq!(gpui("alt+?"), "alt-?");
        assert_eq!(gpui("alt+shift+/"), "alt-shift-/");
        assert_eq!(Key::parse("ctrl+pgdn", linux).unwrap().name, "pagedown");
        assert_eq!(Key::parse("option+x", linux).unwrap().spelling(), "alt+x");
        assert_eq!(Key::parse("f5", linux).unwrap().spelling(), "f5");
        // mod is the Mac's cmd and everyone else's ctrl.
        assert_eq!(Key::parse("mod+p", linux).unwrap().spelling(), "ctrl+p");
        assert_eq!(
            Key::parse("mod+p", System::Mac).unwrap().spelling(),
            "cmd+p"
        );
        for bad in [
            "",
            "ctrl+",
            "ctrl",
            "hyper+k",
            "ctrl+banana",
            "f25",
            "ctrl++k",
        ] {
            assert!(Key::parse(bad, linux).is_err(), "{bad} was read");
        }
    }

    #[test]
    fn each_system_writes_keys_its_own_way() {
        let key = |text| Key::parse(text, System::Linux).unwrap();
        assert_eq!(key("alt+shift+k").label(System::Linux), "Alt+Shift+K");
        assert_eq!(key("shift+pageup").label(System::Linux), "Shift+PgUp");
        assert_eq!(key("super+k").label(System::Linux), "Super+K");
        assert_eq!(key("cmd+k").label(System::Windows), "Win+K");
        assert_eq!(key("ctrl+escape").label(System::Windows), "Ctrl+Esc");
        assert_eq!(key("ctrl+enter").label(System::Linux), "Ctrl+Enter");
        assert_eq!(
            key("ctrl+shift+backspace").label(System::Linux),
            "Ctrl+Shift+Backspace"
        );
        assert_eq!(
            key("alt+shift+down").label(System::Windows),
            "Alt+Shift+Down"
        );
        assert_eq!(key("ctrl+f6").label(System::Linux), "Ctrl+F6");
        assert_eq!(key("ctrl++").label(System::Linux), "Ctrl++");
        assert_eq!(key("ctrl+,").label(System::Windows), "Ctrl+,");
        assert_eq!(
            key("alt+shift+pagedown").label(System::Linux),
            "Alt+Shift+PgDn"
        );
        assert_eq!(key("shift+insert").label(System::Linux), "Shift+Insert");
        assert_eq!(key("escape").label(System::Linux), "Esc");
        // keys.json keeps its own spelling, lowercase.
        assert_eq!(key("ctrl+shift+k").spelling(), "ctrl+shift+k");
        assert_eq!(key("shift+cmd+t").label(System::Mac), "⇧⌘T");
        assert_eq!(key("cmd+alt+s").label(System::Mac), "⌥⌘S");
        assert_eq!(key("cmd+,").label(System::Mac), "⌘,");
        assert_eq!(key("ctrl+shift+tab").label(System::Mac), "⌃⇧⇥");
        assert_eq!(key("shift+cmd+down").label(System::Mac), "⇧⌘ Down");
        assert_eq!(key("shift+pageup").label(System::Mac), "⇧ PgUp");
        assert_eq!(key("cmd+space").label(System::Mac), "⌘ Space");
        assert_eq!(key("cmd+f5").label(System::Mac), "⌘F5");
        assert_eq!(key("enter").label(System::Mac), "↩");
    }

    // A tester's alt+g opened an assistant instead of the picker: on
    // Windows no default holds alt, nor a key graphics drivers' recorders
    // take with ctrl+shift.
    #[test]
    fn windows_keeps_off_the_keys_other_programs_take() {
        let windows = default_keys(System::Windows);
        let recorders = ["e", "g", "i", "l", "o", "r", "s"];
        for (entry, keys) in ENTRIES.iter().zip(&windows) {
            for key in keys {
                assert!(!key.alt, "{} has {}", entry.id, key.spelling());
                assert!(!key.cmd, "{} has {}", entry.id, key.spelling());
                let ctrl_shift = key.ctrl && key.shift && !key.alt && !key.cmd;
                assert!(
                    !(ctrl_shift && recorders.contains(&key.name.as_str())),
                    "{} has {}",
                    entry.id,
                    key.spelling()
                );
            }
        }
        assert_eq!(defaults(System::Windows, "new-tab"), ["ctrl+shift+n"]);
        assert_eq!(defaults(System::Windows, "open-session"), ["ctrl+shift+p"]);
        assert_eq!(defaults(System::Windows, "rename-tab"), ["f2"]);
        assert_eq!(
            defaults(System::Windows, "copy"),
            ["ctrl+shift+c", "ctrl+insert"]
        );
    }

    #[test]
    fn ctrl_v_pastes_on_windows_and_reaches_claude_elsewhere() {
        assert!(defaults(System::Windows, "paste").contains(&"ctrl+v"));
        for system in [System::Linux, System::Mac] {
            assert!(!defaults(system, "paste").contains(&"ctrl+v"));
        }
    }

    #[test]
    fn a_press_reads_as_the_key_kennel_writes() {
        let linux = System::Linux;
        let pressed = |ctrl, alt, shift, cmd, name, system| {
            Key::pressed(ctrl, alt, shift, cmd, name, system).map(|k| k.spelling())
        };
        assert_eq!(
            pressed(true, false, true, false, "T", linux).as_deref(),
            Some("ctrl+shift+t")
        );
        assert_eq!(
            pressed(false, true, false, false, "/", linux).as_deref(),
            Some("alt+/")
        );
        assert_eq!(
            pressed(false, false, false, false, "f2", linux).as_deref(),
            Some("f2")
        );
        assert_eq!(
            pressed(true, false, false, false, "+", linux).as_deref(),
            Some("ctrl++")
        );
        // A Mac reports ⇧⌘] as cmd-}: back to shift and ].
        let mac = System::Mac;
        let key = Key::pressed(false, false, false, true, "}", mac).unwrap();
        assert_eq!(key.spelling(), "shift+cmd+]");
        assert_eq!(key.gpui(mac), "cmd-}");
        // Nothing kennel can name.
        assert_eq!(pressed(false, false, false, false, "capslock", linux), None);
        assert_eq!(pressed(false, false, false, false, "control", linux), None);
    }

    fn spelled(keys: &[Vec<Key>], id: &str) -> Vec<String> {
        keys[index(id).unwrap()].iter().map(Key::spelling).collect()
    }

    #[test]
    fn a_key_given_to_one_action_leaves_the_other_or_swaps() {
        let linux = System::Linux;
        let keys = default_keys(linux);
        let new_tab = index("new-tab").unwrap();
        let taken = Key::parse("ctrl+shift+t", linux).unwrap();
        assert_eq!(
            owners(&keys, new_tab, &taken),
            [index("reopen-tab").unwrap()]
        );
        let moved = given(&keys, new_tab, &taken, false, linux);
        assert_eq!(spelled(&moved, "new-tab"), ["ctrl+shift+t"]);
        assert!(spelled(&moved, "reopen-tab").is_empty());
        let swapped = given(&keys, new_tab, &taken, true, linux);
        assert_eq!(spelled(&swapped, "reopen-tab"), ["alt+n"]);
        // The other keeps the rest, the swapped key where the taken one was.
        let close = Key::parse("alt+w", linux).unwrap();
        let swapped = given(&keys, new_tab, &close, true, linux);
        assert_eq!(spelled(&swapped, "close-tab"), ["alt+n", "ctrl+shift+w"]);
        // A key an owner can't have stays behind: enter on a card can't go
        // where a terminal has focus.
        let wake = index("wake-tab").unwrap();
        let alt_n = Key::parse("alt+n", linux).unwrap();
        let swapped = given(&keys, wake, &alt_n, true, linux);
        assert_eq!(spelled(&swapped, "wake-tab"), ["alt+n"]);
        assert!(spelled(&swapped, "new-tab").is_empty());
        // Keys that never meet are no one's to give up.
        let retry = index("retry-tab").unwrap();
        let alt_b = Key::parse("alt+b", linux).unwrap();
        assert!(owners(&keys, retry, &alt_b).is_empty());
    }

    #[test]
    fn a_reset_takes_its_keys_back() {
        let linux = System::Linux;
        let keys = default_keys(linux);
        let new_tab = index("new-tab").unwrap();
        let reopen = index("reopen-tab").unwrap();
        let taken = Key::parse("ctrl+shift+t", linux).unwrap();
        let moved = given(&keys, new_tab, &taken, false, linux);
        let back = reset(&moved, reopen, linux);
        assert_eq!(spelled(&back, "reopen-tab"), ["ctrl+shift+t"]);
        // new-tab lost the key it took, and gets its own back.
        assert_eq!(back, keys);
        // A swap undone from either side puts both back.
        let swapped = given(&keys, new_tab, &taken, true, linux);
        assert_eq!(reset(&swapped, new_tab, linux), keys);
        assert_eq!(reset(&swapped, reopen, linux), keys);
        // An entry's own key someone else still holds stays theirs.
        let alt_n = Key::parse("alt+n", linux).unwrap();
        let held = given(&moved, index("inbox").unwrap(), &alt_n, false, linux);
        let back = reset(&held, reopen, linux);
        assert!(spelled(&back, "new-tab").is_empty());
        assert_eq!(spelled(&back, "inbox"), ["alt+n"]);
    }

    // The system's own full screen key where a program in a tab can't
    // want it, and no alt key on Windows, whose overlays take them.
    #[test]
    fn full_screen_has_a_key_on_every_system() {
        assert_eq!(defaults(System::Mac, "full-screen"), ["ctrl+cmd+f"]);
        assert_eq!(defaults(System::Linux, "full-screen"), ["alt+shift+enter"]);
        assert_eq!(defaults(System::Windows, "full-screen"), ["shift+f11"]);
        let entry = ENTRIES.iter().find(|e| e.id == "full-screen").unwrap();
        for system in [System::Linux, System::Mac, System::Windows] {
            for text in defaults(system, "full-screen") {
                let key = Key::parse(text, system).unwrap();
                let checked = keymap_file::check(&key, "full-screen", entry, system);
                assert_eq!(checked, Ok(None), "{text} on {system:?}");
            }
        }
    }

    #[test]
    fn the_mac_uses_cmd_and_never_takes_undo_or_hide() {
        let mac = default_keys(System::Mac);
        for (entry, keys) in ENTRIES.iter().zip(&mac) {
            for key in keys {
                // A terminal-wide key needs cmd, or ctrl+tab as everywhere,
                // or is option with an arrow, which types no character.
                if entry.binds[0].0 == CONTEXT || entry.binds[0].0 == KEY_CONTEXT {
                    let word = ["alt+left", "alt+right"].contains(&key.spelling().as_str());
                    assert!(
                        key.cmd || key.spelling().starts_with("ctrl+") || word,
                        "{}",
                        entry.id
                    );
                }
                for taken in ["cmd+z", "cmd+h", "cmd+m", "cmd+tab", "cmd+space"] {
                    assert_ne!(key.spelling(), taken, "{}", entry.id);
                }
            }
        }
        assert!(!mac.iter().flatten().any(|k| k.ctrl && k.alt));
    }

    // What a Mac's Terminal and text fields do, and nothing a program in
    // the tab could have read: cmd never reaches it.
    #[test]
    fn the_mac_has_its_terminal_keys() {
        let mac = |id| defaults(System::Mac, id);
        assert_eq!(mac("clear-screen"), ["cmd+k"]);
        assert_eq!(mac("select-all"), ["cmd+a"]);
        assert_eq!(mac("delete-to-line-start"), ["cmd+backspace"]);
        assert_eq!(mac("line-start"), ["cmd+left"]);
        assert_eq!(mac("line-end"), ["cmd+right"]);
        assert_eq!(mac("word-back"), ["alt+left"]);
        assert_eq!(mac("word-forward"), ["alt+right"]);
        let key = |text| Key::parse(text, System::Mac).unwrap();
        assert_eq!(key("cmd+backspace").label(System::Mac), "⌘⌫");
        assert_eq!(key("alt+left").label(System::Mac), "⌥ Left");
        assert_eq!(key("cmd+left").gpui(System::Mac), "cmd-left");
    }

    // A Mac reports ⇧⌘] as cmd-}, and GPUI matches exactly, so a binding
    // with shift and any one character but a letter would never fire.
    #[test]
    fn the_mac_binds_shifted_characters_as_it_reports_them() {
        let mac = System::Mac;
        for key in default_keys(mac).iter().flatten() {
            let gpui = key.gpui(mac);
            let name = gpui.rsplit('-').next().unwrap_or_default();
            let letter = name.len() == 1 && name.chars().all(|c| c.is_ascii_lowercase());
            assert!(
                !gpui.contains("shift-") || letter || name.chars().count() > 1,
                "{gpui}"
            );
        }
        let key = |text| Key::parse(text, mac).unwrap();
        assert_eq!(key("shift+cmd+]").gpui(mac), "cmd-}");
        assert_eq!(key("shift+cmd+[").gpui(mac), "cmd-{");
        assert_eq!(key("cmd+shift+/").gpui(mac), "cmd-?");
        assert_eq!(key("shift+cmd+=").gpui(mac), "cmd-+");
        assert_eq!(key("shift+cmd+3").gpui(mac), "cmd-#");
        // Letters and named keys keep shift, and the label keeps the key.
        assert_eq!(key("shift+cmd+t").gpui(mac), "shift-cmd-t");
        assert_eq!(key("shift+cmd+down").gpui(mac), "shift-cmd-down");
        assert_eq!(key("shift+cmd+]").label(mac), "⇧⌘]");
        // Elsewhere shift stays: Linux binds both spellings itself.
        assert_eq!(key("shift+ctrl+]").gpui(System::Linux), "ctrl-shift-]");
    }

    #[test]
    fn labels_split_and_search_on_every_system() {
        assert_eq!(label_parts("alt+shift+k"), ["alt", "shift", "k"]);
        assert_eq!(label_parts("ctrl++"), ["ctrl", "+"]);
        assert_eq!(label_parts("⌥⌘S"), ["⌥⌘", "S"]);
        assert_eq!(label_words("⇧⌘T"), ["shift", "cmd", "command", "t"]);
        assert_eq!(label_words("win+k"), ["win", "k"]);
        assert_eq!(label_parts("Alt+Shift+K"), ["Alt", "Shift", "K"]);
        assert_eq!(label_words("Ctrl+Shift+PgUp"), ["ctrl", "shift", "pgup"]);
        assert_eq!(label_words("⌃⇥"), ["ctrl", "control", "⇥"]);
    }

    #[test]
    fn tab_numbers_in_a_row_read_as_a_range() {
        let keys = |list: [&str; 9]| -> Vec<Option<String>> {
            list.iter()
                .map(|k| (!k.is_empty()).then(|| k.to_string()))
                .collect()
        };
        let ctrl = [
            "ctrl+1", "ctrl+2", "ctrl+3", "ctrl+4", "ctrl+5", "ctrl+6", "ctrl+7", "ctrl+8",
            "ctrl+9",
        ];
        assert_eq!(number_ranges(&keys(ctrl)), ["ctrl+1–9"]);
        assert_eq!(tab_numbers(), ["Ctrl+1–9"]);
        let mut moved = ctrl;
        moved[2] = "alt+3";
        assert_eq!(
            number_ranges(&keys(moved)),
            ["ctrl+1–2", "alt+3", "ctrl+4–9"]
        );
        let mut gaps = ctrl;
        gaps[4] = "";
        gaps[8] = "alt+x";
        assert_eq!(
            number_ranges(&keys(gaps)),
            ["ctrl+1–4", "ctrl+6–8", "alt+x"]
        );
        let mac = ["⌘1", "⌘2", "⌘3", "⌘4", "⌘5", "⌘6", "⌘7", "⌘8", "⌘9"];
        assert_eq!(number_ranges(&keys(mac)), ["⌘1–9"]);
        assert!(number_ranges(&keys([""; 9])).is_empty());
    }

    #[test]
    fn lookups_follow_the_live_keys() {
        assert_eq!(shown("quit"), ["Alt+Q", "Ctrl+Shift+Q"]);
        assert_eq!(first("new-tab").as_deref(), Some("Alt+N"));
        assert_eq!(first("close-window"), None);
        assert_eq!(last("quit").as_deref(), Some("Ctrl+Shift+Q"));
        assert_eq!(last("close-window"), None);
        assert_eq!(key("close-window"), "");
        assert_eq!(
            fill("{zoom-in} bigger, {zoom-out} smaller"),
            "Ctrl+= bigger, Ctrl+- smaller"
        );
        assert_eq!(fill("{close-window} closes"), "no key closes");
        assert_eq!(fill("{file}:{line} {"), "{file}:{line} {");
        // A clause in brackets goes whole when its key is gone.
        assert_eq!(
            fill("[{close-window}, or ]the button at its top"),
            "the button at its top"
        );
        assert_eq!(fill("see them[. {quit} quits]"), "see them. Alt+Q quits");
        assert_eq!(
            fill("[{zoom-in} bigger, ][{close-window} closes, ][{zoom-reset} resets]"),
            "Ctrl+= bigger, Ctrl+0 resets"
        );
        assert_eq!(
            fill("[{zoom-in} bigger, ][{close-window} closes]"),
            "Ctrl+= bigger"
        );
        assert_eq!(fill("[a note] and [{nothing}]"), "[a note] and [{nothing}]");
        assert_eq!(action("new-tab").unwrap().name(), "kennel::NewTab");
    }
}
