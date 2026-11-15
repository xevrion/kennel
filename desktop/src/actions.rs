use gpui_kit::{Action, App, KeyBinding};

// The root view's key context. Key bindings run before the terminal's own key
// handler sees the key, so keys bound here are taken from the program in the
// tab; keys.rs says which ones kennel takes by default and why.
pub const CONTEXT: &str = "Kennel";
// A sleeping, exited or failed tab's card. Enter only wakes from there, never
// while a terminal has focus, and alt+r, which claude and codex use, is free
// there to try a failed start again.
pub const CARD: &str = "Card";
// The sidebar's list while tabs are selected in it. No terminal has focus
// then, so enter is free to wake them.
pub const LIST: &str = "TabList";
// Dialogs, the palette, the context menu and the inline rename.
pub const OVERLAY: &str = "Overlay";
// Confirm dialogs, where y and n answer and left and right move the focus.
pub const CONFIRM: &str = "Confirm";
// The tab and folder menu, where right opens "move to" and left closes it.
pub const MENU: &str = "Menu";
// The folder environment dialog, where enter makes a new line.
pub const ENV: &str = "Env";
// The new tab dialog, where alt+b turns "in a new worktree" on and off and
// alt+m opens "More agents". No terminal has focus while it is open, so the
// keys are free to take.
pub const NEW_TAB: &str = "NewTab";
// The composer for a tab's next message (ui/composer.rs), where esc closes
// it and enter queues.
pub const COMPOSER: &str = "Composer";
// The inbox, which has no text field, so r is free to mark everything read.
pub const INBOX: &str = "Inbox";
// The session library (ui/library.rs). Its search field takes typing, so its
// own keys come with alt; no terminal has focus there.
pub const LIBRARY: &str = "Library";
// The session picker (ui/picker.rs), whose search field takes typing too.
pub const PICKER: &str = "Picker";
// The offer of yesterday's sessions at start (ui/pick_up.rs), which has no
// text field, so p is free to pick from them.
pub const PICK_UP: &str = "PickUp";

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
        InterfaceBigger,
        InterfaceSmaller,
        InterfaceReset,
        ShowUsage,
        QueueMessage,
        CloseComposer,
        ShowInbox,
        NoteTab,
        OpenLibrary,
        WhoWrote,
        ShowTimeline,
    ]
);

gpui_kit::actions!(inbox, [MarkAllRead]);

gpui_kit::actions!(library, [ByDay, ThisFolder, NextAgent]);

// On the session the picker's or the library's highlight is on.
gpui_kit::actions!(session, [CopySessionId, CopyTranscriptPath, ForkSession]);

gpui_kit::actions!(pick_up, [PickSessions]);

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
        FocusTask,
        MoreAgents
    ]
);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = kennel, no_json)]
pub struct SelectTab(pub usize);

// kennel's own keys, which you can change, come from keys.rs; the ones
// bound here are fixed: moving through a dialog, a menu or a confirm.
pub fn bind(cx: &mut App) {
    crate::keys::bind(cx);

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
    cx.bind_keys([KeyBinding::new("escape", CloseComposer, Some(COMPOSER))]);
    cx.bind_keys([KeyBinding::new("r", MarkAllRead, Some(INBOX))]);
    cx.bind_keys([KeyBinding::new("p", PickSessions, Some(PICK_UP))]);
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
