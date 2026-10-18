use gpui_kit::{Action, App, KeyBinding};

// The root view's key context. Key bindings run before the terminal's own key
// handler sees the key, so this list stays limited to keys kennel owns;
// everything else goes to the program in the tab. Claude and codex use the
// ctrl+letter keys and alt+o, alt+r, alt+p, alt+t, alt+b, alt+f, alt+d,
// alt+up, alt+down and alt+enter, so none of those appear here. Neither do
// function keys, which htop and mc use in shell tabs.
pub const CONTEXT: &str = "Kennel";
// A sleeping, exited or failed tab's card. Enter only wakes from there, never
// while a terminal has focus, and alt+r, which claude and codex use, is free
// there to try a failed start again.
pub const CARD: &str = "Card";
// Dialogs, the palette, the context menu and the inline rename.
pub const OVERLAY: &str = "Overlay";
// Confirm dialogs, where y and n answer and left and right move the focus.
pub const CONFIRM: &str = "Confirm";
// The tab and folder menu, where right opens "move to" and left closes it.
pub const MENU: &str = "Menu";
// The folder environment dialog, where enter makes a new line.
pub const ENV: &str = "Env";
// The new tab dialog, where alt+b turns "in a new worktree" on and off. No
// terminal has focus while it is open, so the key is free to take.
pub const NEW_TAB: &str = "NewTab";
// The composer for a tab's next message (ui/composer.rs), where esc closes
// it and enter queues.
pub const COMPOSER: &str = "Composer";
// The inbox, which has no text field, so r is free to mark everything read.
pub const INBOX: &str = "Inbox";

gpui_kit::actions!(
    kennel,
    [
        NewTab,
        ReopenTab,
        OpenSession,
        QuickSwitch,
        NeedsYou,
        NextTab,
        PrevTab,
        MoveTabDown,
        MoveTabUp,
        RenameTab,
        SleepTab,
        SleepIdle,
        WakeTab,
        RetryTab,
        CloseTab,
        ToggleSidebar,
        HideSleeping,
        Help,
        Quit,
        CloseWindow,
        NewFolder,
        Settings,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ShowUsage,
        QueueMessage,
        CloseComposer,
        ShowInbox,
        NoteTab,
    ]
);

gpui_kit::actions!(inbox, [MarkAllRead]);

gpui_kit::actions!(
    overlay,
    [
        Up,
        Down,
        PageUp,
        PageDown,
        Complete,
        Submit,
        Cancel,
        Prev,
        Next,
        Yes,
        No,
        ToggleWorktree,
        FocusTask
    ]
);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = kennel, no_json)]
pub struct SelectTab(pub usize);

pub fn bind(cx: &mut App) {
    let root = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("alt-n", NewTab, root),
        KeyBinding::new("alt-g", OpenSession, root),
        KeyBinding::new("alt-j", NextTab, root),
        KeyBinding::new("alt-k", PrevTab, root),
        KeyBinding::new("alt-shift-j", MoveTabDown, root),
        KeyBinding::new("alt-shift-k", MoveTabUp, root),
        KeyBinding::new("alt-e", RenameTab, root),
        KeyBinding::new("alt-z", SleepTab, root),
        KeyBinding::new("alt-shift-z", SleepIdle, root),
        KeyBinding::new("alt-w", CloseTab, root),
        KeyBinding::new("alt-s", ToggleSidebar, root),
        KeyBinding::new("alt-shift-h", HideSleeping, root),
        KeyBinding::new("alt-/", Help, root),
        KeyBinding::new("alt-shift-/", Help, root),
        KeyBinding::new("alt-?", Help, root),
        KeyBinding::new("alt-q", Quit, root),
        // As in GNOME Terminal and Konsole. Not ctrl+q, which programs in a
        // terminal take for themselves.
        KeyBinding::new("ctrl-shift-q", Quit, root),
        // The tab waiting on you. Not ctrl+shift+u: input methods like IBus
        // keep it for typing unicode by its code.
        KeyBinding::new("alt-u", NeedsYou, root),
        // Like a browser: the tab closed last comes back. New tabs are alt+n.
        KeyBinding::new("ctrl-shift-t", ReopenTab, root),
        // Plan limits, as in usage limits.
        KeyBinding::new("alt-l", ShowUsage, root),
        // The quick look on the tab's images, beside alt+i for the inbox. Not
        // taken by claude, codex or a shell's line editor.
        KeyBinding::new("alt-shift-i", crate::ui::quicklook::LookAtImages, root),
        KeyBinding::new("ctrl-shift-p", OpenSession, root),
        // Not ctrl+k: claude, codex and the shell all kill to the end of the
        // line with it, and alt+k is the previous tab.
        KeyBinding::new("ctrl-shift-k", QuickSwitch, root),
        KeyBinding::new("ctrl-tab", NextTab, root),
        KeyBinding::new("ctrl-shift-tab", PrevTab, root),
        KeyBinding::new("ctrl-shift-w", CloseTab, root),
        KeyBinding::new("ctrl-shift-n", NewFolder, root),
        KeyBinding::new("ctrl-,", Settings, root),
        // The terminal font, like in Ghostty and browsers. Plus is shift+=
        // on most layouts, so both spellings are bound.
        KeyBinding::new("ctrl-=", ZoomIn, root),
        KeyBinding::new("ctrl-+", ZoomIn, root),
        KeyBinding::new("ctrl-shift-=", ZoomIn, root),
        KeyBinding::new("ctrl--", ZoomOut, root),
        KeyBinding::new("ctrl-0", ZoomReset, root),
        // What happened in the other tabs: i for inbox.
        KeyBinding::new("alt-i", ShowInbox, root),
        // Next to alt+e, which renames.
        KeyBinding::new("alt-shift-e", NoteTab, root),
    ]);
    cx.bind_keys((1..=9).map(|n| KeyBinding::new(&format!("ctrl-{n}"), SelectTab(n - 1), root)));
    cx.bind_keys([
        KeyBinding::new("enter", WakeTab, Some(CARD)),
        KeyBinding::new("alt-r", RetryTab, Some(CARD)),
    ]);

    let overlay = Some(OVERLAY);
    cx.bind_keys([
        KeyBinding::new("up", Up, overlay),
        KeyBinding::new("down", Down, overlay),
        KeyBinding::new("ctrl-p", Up, overlay),
        KeyBinding::new("ctrl-n", Down, overlay),
        KeyBinding::new("pageup", PageUp, overlay),
        KeyBinding::new("pagedown", PageDown, overlay),
        KeyBinding::new("tab", Complete, overlay),
        KeyBinding::new("enter", Submit, overlay),
        KeyBinding::new("escape", Cancel, overlay),
    ]);
    cx.bind_keys([KeyBinding::new("ctrl-s", Submit, Some(ENV))]);
    cx.bind_keys([KeyBinding::new("alt-b", ToggleWorktree, Some(NEW_TAB))]);
    // The task field, like alt+b: no terminal has focus in the dialog.
    cx.bind_keys([KeyBinding::new("alt-t", FocusTask, Some(NEW_TAB))]);
    // A message for when the agent is free, as in "after". Not alt+m,
    // which claude takes for its modes, nor alt+q, which quits.
    cx.bind_keys([
        KeyBinding::new("alt-a", QueueMessage, root),
        KeyBinding::new("escape", CloseComposer, Some(COMPOSER)),
    ]);
    cx.bind_keys([KeyBinding::new("r", MarkAllRead, Some(INBOX))]);
    cx.bind_keys([
        KeyBinding::new("left", Prev, Some(MENU)),
        KeyBinding::new("right", Next, Some(MENU)),
    ]);
    let confirm = Some(CONFIRM);
    cx.bind_keys([
        KeyBinding::new("y", Yes, confirm),
        KeyBinding::new("n", No, confirm),
        KeyBinding::new("left", Prev, confirm),
        KeyBinding::new("right", Next, confirm),
        KeyBinding::new("tab", Next, confirm),
        KeyBinding::new("shift-tab", Prev, confirm),
    ]);
}
