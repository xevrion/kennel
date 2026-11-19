use gpui_kit::{Action, App, KeyBinding, NoAction};

use crate::platform::System;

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
// A button, switch or other control that has the keys (controls::keyable):
// tab goes on from it, enter and space press it, esc leaves it.
pub const CONTROL: &str = "Control";
// Confirm dialogs, where y and n answer and left and right move the focus.
pub const CONFIRM: &str = "Confirm";
// The tab and folder menu, where right opens "move to" and left closes it.
pub const MENU: &str = "Menu";
// The folder environment dialog, where enter makes a new line.
pub const ENV: &str = "Env";
// The new tab dialog, where alt+b turns "in a new worktree" on and off,
// alt+r racing the task across agents, and alt+m opens "More agents". No terminal has focus while it is open, so the
// keys are free to take.
pub const NEW_TAB: &str = "NewTab";
// The composer for a tab's next message (ui/composer.rs), where esc closes
// it and enter queues.
pub const COMPOSER: &str = "Composer";
// The inbox, which has no text field, so r is free to mark everything read
// and s to snooze the selected row's tab.
pub const INBOX: &str = "Inbox";
// A tab's timeline (ui/timeline.rs), which has no text field either.
pub const TIMELINE: &str = "Timeline";
// The session library (ui/library.rs). Its search field takes typing, so its
// own keys come with alt; no terminal has focus there.
pub const LIBRARY: &str = "Library";
// The session picker (ui/picker.rs), whose search field takes typing too.
pub const PICKER: &str = "Picker";
// The offer of yesterday's sessions at start (ui/pick_up.rs), which has no
// text field, so p is free to pick from them.
pub const PICK_UP: &str = "PickUp";
// A race's compare view (ui/race.rs), which has no text field, so space
// ticks, k keeps the selected lane and m copies the receipts.
pub const RACE: &str = "Race";
// The workspace switcher (ui/workspaces.rs), which has no text field, so a
// digit picks a workspace, n makes one, r renames, a picks its account,
// delete deletes and shift with an arrow moves one up or down the list.
pub const SPACES: &str = "Spaces";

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
        ToggleFullScreen,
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
        HandOffSession,
        SwitchAccount,
        CloseComposer,
        ShowInbox,
        NoteTab,
        OpenLibrary,
        WhoWrote,
        ShowTimeline,
        CompareRace,
        FocusControls,
        SnoozeTab,
        CopyAnswer,
        WatchTab,
        SavedPrompts,
        OpenInEditor,
        ToggleMini,
        PeekTab,
    ]
);

// Split view: the panes of the workspace on screen (ui/panes.rs).
gpui_kit::actions!(
    pane,
    [
        SplitPane,
        ClosePane,
        FocusPaneLeft,
        FocusPaneRight,
        FocusPaneUp,
        FocusPaneDown,
        ZoomPane,
    ]
);

// Workspaces: the switcher, and the next and previous one (ui/workspaces.rs).
gpui_kit::actions!(
    workspaces,
    [
        ShowWorkspaces,
        NextWorkspace,
        PrevWorkspace,
        NewWorkspace,
        RenameWorkspace,
        DeleteWorkspace,
        WorkspaceAccount,
        WorkspaceUp,
        WorkspaceDown,
    ]
);

// A workspace by its number in the switcher, from 1.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = kennel, no_json)]
pub struct PickWorkspace(pub usize);

// A control that has the keys (controls::CONTROL): tab and shift+tab go
// on to the next and the one before, esc gives the keys back.
gpui_kit::actions!(control, [NextControl, PrevControl, LeaveControl]);

gpui_kit::actions!(inbox, [MarkAllRead, SnoozeSelected]);

// In the inbox and the timeline: what the selected turn did, as Markdown
// (ui/receipt.rs).
gpui_kit::actions!(receipt, [CopyReceipt]);

gpui_kit::actions!(library, [ByDay, ThisFolder, NextAgent, NextSpan]);

// On the session the picker's or the library's highlight is on.
gpui_kit::actions!(session, [CopySessionId, CopyTranscriptPath, ForkSession]);

gpui_kit::actions!(pick_up, [PickSessions]);

gpui_kit::actions!(race, [TickRace, KeepRaceLane]);

gpui_kit::actions!(
    overlay,
    [
        Up,
        Down,
        PageUp,
        PageDown,
        Complete,
        Back,
        Submit,
        Cancel,
        Prev,
        Next,
        Yes,
        No,
        ToggleWorktree,
        FocusTask,
        MoreAgents,
        ToggleRace
    ]
);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = kennel, no_json)]
pub struct SelectTab(pub usize);

// kennel's own keys, which you can change, come from keys.rs; the ones
// bound here are fixed: moving through a dialog, a menu or a confirm.
pub fn bind(cx: &mut App) {
    crate::keys::bind(cx);
    cx.bind_keys(fixed(crate::platform::SYSTEM));
}

fn fixed(system: System) -> Vec<KeyBinding> {
    let overlay = Some(OVERLAY);
    let mut keys = vec![
        KeyBinding::new("up", Up, overlay),
        KeyBinding::new("down", Down, overlay),
        KeyBinding::new("ctrl-p", Up, overlay),
        KeyBinding::new("ctrl-n", Down, overlay),
        KeyBinding::new("pageup", PageUp, overlay),
        KeyBinding::new("pagedown", PageDown, overlay),
        KeyBinding::new("tab", Complete, overlay),
        KeyBinding::new("shift-tab", Back, overlay),
        KeyBinding::new("enter", Submit, overlay),
        KeyBinding::new("escape", Cancel, overlay),
        KeyBinding::new("escape", CloseComposer, Some(COMPOSER)),
        KeyBinding::new("r", MarkAllRead, Some(INBOX)),
        KeyBinding::new("s", SnoozeSelected, Some(INBOX)),
        KeyBinding::new("p", PickSessions, Some(PICK_UP)),
        KeyBinding::new("space", TickRace, Some(RACE)),
        KeyBinding::new("k", KeepRaceLane, Some(RACE)),
        KeyBinding::new("left", Prev, Some(MENU)),
        KeyBinding::new("right", Next, Some(MENU)),
    ];
    keys.extend(
        crate::platform::cancel_keys(system)
            .iter()
            .map(|key| KeyBinding::new(&key.replace('+', "-"), Cancel, overlay)),
    );
    let spaces = Some(SPACES);
    keys.extend((1..=9).map(|n| KeyBinding::new(&n.to_string(), PickWorkspace(n), spaces)));
    keys.extend([
        KeyBinding::new("n", NewWorkspace, spaces),
        KeyBinding::new("r", RenameWorkspace, spaces),
        KeyBinding::new("a", WorkspaceAccount, spaces),
        KeyBinding::new("delete", DeleteWorkspace, spaces),
        KeyBinding::new("backspace", DeleteWorkspace, spaces),
        KeyBinding::new("shift-up", WorkspaceUp, spaces),
        KeyBinding::new("shift-down", WorkspaceDown, spaces),
    ]);
    let confirm = Some(CONFIRM);
    keys.extend([
        KeyBinding::new("y", Yes, confirm),
        KeyBinding::new("n", No, confirm),
        KeyBinding::new("left", Prev, confirm),
        KeyBinding::new("right", Next, confirm),
        KeyBinding::new("tab", Next, confirm),
        KeyBinding::new("shift-tab", Prev, confirm),
    ]);
    // Enter and space are GPUI's own press of the control that has the
    // keys, once nothing else takes them, so the dialog's enter and the
    // card's wake stand aside there.
    let control = Some(CONTROL);
    keys.extend([
        KeyBinding::new("tab", NextControl, control),
        KeyBinding::new("shift-tab", PrevControl, control),
        KeyBinding::new("escape", LeaveControl, control),
        KeyBinding::new("enter", NoAction, control),
        KeyBinding::new("space", NoAction, control),
    ]);
    keys
}

#[cfg(test)]
mod tests {
    use gpui_kit::{DummyKeyboardMapper, Keymap, Keystroke};

    use super::*;
    use crate::keys::{self, Key};
    use crate::platform::System;

    const SYSTEMS: [System; 3] = [System::Linux, System::Mac, System::Windows];

    // The keymap as `bind` builds it: kennel's own keys, then the fixed
    // ones, which win where both bind a key in the same context.
    fn keymap(keys: &[Vec<Key>], system: System) -> Keymap {
        let (mut bindings, _) = keys::bindings_for(keys, system, &DummyKeyboardMapper);
        bindings.extend(fixed(system));
        Keymap::new(bindings)
    }

    // What a key runs with the keys on the innermost of `contexts`, as
    // GPUI picks it: the deepest context first, then the latest binding.
    fn runs_in(keymap: &Keymap, key: &str, contexts: &[&str]) -> Option<&'static str> {
        let stack: Vec<_> = contexts
            .iter()
            .map(|c| gpui_kit::KeyContext::parse(c).unwrap())
            .collect();
        let (found, _) = keymap.bindings_for_input(&[Keystroke::parse(key).unwrap()], &stack);
        found.first().map(|b| b.action().name())
    }

    fn runs(key: &str, contexts: &[&str]) -> Option<&'static str> {
        runs_in(
            &keymap(&keys::default_keys(System::Linux), System::Linux),
            key,
            contexts,
        )
    }

    #[test]
    fn on_a_control_enter_and_space_press_it_and_tab_moves_on() {
        for system in SYSTEMS {
            let keymap = keymap(&keys::default_keys(system), system);
            let runs = |key, contexts: &[&str]| runs_in(&keymap, key, contexts);
            // What the keys run without a control, so the lines below
            // show the control taking them away.
            assert_eq!(runs("enter", &[CONTEXT, OVERLAY]), Some("overlay::Submit"));
            assert_eq!(runs("enter", &[CONTEXT, CARD]), Some("kennel::WakeTab"));
            let control = [CONTEXT, OVERLAY, CONTROL];
            assert_eq!(runs("enter", &control), None);
            assert_eq!(runs("space", &control), None);
            assert_eq!(runs("tab", &control), Some("control::NextControl"));
            assert_eq!(runs("shift-tab", &control), Some("control::PrevControl"));
            assert_eq!(runs("escape", &control), Some("control::LeaveControl"));
            // A control on a card or in the window: enter presses it there too.
            assert_eq!(runs("enter", &[CONTEXT, CARD, CONTROL]), None);
            assert_eq!(
                runs("escape", &[CONTEXT, CONTROL]),
                Some("control::LeaveControl")
            );
        }
    }

    // No key of kennel's own is space, but keys.json can make one: on a
    // control, space still presses the control.
    #[test]
    fn space_bound_in_keys_json_stands_aside_on_a_control() {
        let system = System::Linux;
        let mut taken = keys::default_keys(system);
        let wake = keys::index("wake-tab").unwrap();
        taken[wake] = vec![Key::parse("space", system).unwrap()];
        let keymap = keymap(&taken, system);
        assert_eq!(
            runs_in(&keymap, "space", &[CONTEXT, CARD]),
            Some("kennel::WakeTab")
        );
        assert_eq!(runs_in(&keymap, "space", &[CONTEXT, CARD, CONTROL]), None);
    }

    #[test]
    fn in_a_dialog_field_the_keys_are_the_dialogs() {
        let field = [CONTEXT, OVERLAY];
        assert_eq!(runs("enter", &field), Some("overlay::Submit"));
        assert_eq!(runs("tab", &field), Some("overlay::Complete"));
        assert_eq!(runs("shift-tab", &field), Some("overlay::Back"));
        assert_eq!(runs("escape", &field), Some("overlay::Cancel"));
        // A confirm keeps tab for its two answers.
        let confirm = format!("{OVERLAY} {CONFIRM}");
        let confirm = [CONTEXT, confirm.as_str()];
        assert_eq!(runs("tab", &confirm), Some("overlay::Next"));
        assert_eq!(runs("shift-tab", &confirm), Some("overlay::Prev"));
    }

    // cmd+. cancels as esc does on a Mac: a dialog, a question, a menu,
    // and a dialog's control too. Elsewhere it is no key of kennel's.
    #[test]
    fn on_a_mac_cmd_period_cancels_like_esc() {
        let confirm = format!("{OVERLAY} {CONFIRM}");
        let places: [&[&str]; 3] = [
            &[CONTEXT, OVERLAY],
            &[CONTEXT, confirm.as_str()],
            &[CONTEXT, OVERLAY, CONTROL],
        ];
        let mac = keymap(&keys::default_keys(System::Mac), System::Mac);
        for place in places {
            assert_eq!(runs_in(&mac, "cmd-.", place), Some("overlay::Cancel"));
        }
        for system in [System::Linux, System::Windows] {
            let keymap = keymap(&keys::default_keys(system), system);
            assert_eq!(runs_in(&keymap, "cmd-.", &[CONTEXT, OVERLAY]), None);
        }
        assert_eq!(runs_in(&mac, "cmd-.", &[CONTEXT]), None);
    }
}
