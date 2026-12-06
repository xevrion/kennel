use std::cell::{Cell, OnceCell};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::folders::{self, Group, Slot};
use kennel::launch;
use kennel::sets;
use kennel::spaces::Side;
use kennel::state::{Brake, BrakeWindow};
use kennel::text::fit;

use super::branches::Branches;
use super::controls::{icon, key_text, popover_surface};
use super::forms::EnvFor;
use super::prompts::sends;
use super::style::px;
use super::style::{
    DISABLED, H_MENU_LINE, ICON, ICON_SM, R_XS, S4, S8, S10, Type, TypeExt, hairline,
};
use super::tab_row::Renaming;
use super::theme::{self, Tokens};
use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::actions::{MENU, OVERLAY};
use crate::app::{Confirm, Earlier, Kennel, Placing, Tab};
use crate::assets;
use crate::attention::{self, Until};
use crate::brake;
use crate::keys;
use crate::open_file::Place;
use crate::prompts::{NUMBERED, SavedPrompt, one_line};
use crate::terminal::Target as ClickTarget;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Rename,
    // A race folder's: its compare view, and tidying its lanes' worktrees.
    CompareRace,
    TidyRace,
    Sleep,
    Wake,
    NewSession,
    MoveUp,
    MoveDown,
    // Into the folder at this place in the folder list.
    MoveTo(usize),
    MoveToNew,
    // "Move", which opens as a submenu: for a tab pinning and its steps,
    // the folders it can go in, and the other workspaces.
    MoveMenu,
    TakeOut,
    // The tab's timeline, to undo what an agent did.
    Timeline,
    // "Continue In…": the session in a new tab of another agent or
    // account (ui/hand_off.rs).
    HandOff,
    // "Session", which opens as a submenu: handing the session on, its
    // resume command, and a claude tab's sessions before each /clear;
    // then each of those by its place in Kennel::earlier, newest first,
    // the line that turns picking one into forking it and back, and what
    // the submenu says while it reads them or when there are none.
    SessionMenu,
    EarlierAt(usize),
    EarlierFork(bool),
    EarlierReading,
    EarlierNone,
    // The agent's last answer onto the clipboard (ui/answer.rs).
    CopyAnswer,
    // The tab's folder in your editor (open_file::folder_plan).
    OpenInEditor,
    OpenFolder,
    CopyPath,
    CopyResume,
    NewWorktreeTab,
    RemoveWorktree,
    Close,
    NewTabHere,
    // The sidebar's + button's own menu: a tab, or a folder to put tabs in.
    NewTab,
    NewFolder,
    // The account list for the folder (ui/accounts.rs).
    Account,
    Environment,
    Fold,
    Unfold,
    FolderUp,
    FolderDown,
    DeleteFolder,
    // The folder's tabs as a project set, and the set named like the
    // folder, which a set it opened is (ui/sets.rs).
    SaveSet,
    DeleteSet,
    AddNote,
    EditNote,
    Pin,
    Unpin,
    // For a selection, with how many tabs each would act on.
    SleepTabs(usize),
    WakeTabs(usize),
    CloseTabs(usize),
    // For a file path printed in a tab.
    OpenFile,
    // The file picked out in the file manager.
    RevealFile,
    WhoWrote,
    CopyFilePath,
    // The tab's brake (brake.rs), as it is now, which opens the choices as
    // a submenu; then each share of each window it can stop at, and none.
    // Before kennel has the account's figures it says the choices wait for
    // them, and a brake kept on a window the account doesn't report says
    // it can't stop the tab.
    BrakeMenu(Option<Brake>),
    BrakeAt(Brake),
    BrakeOff,
    BrakeWaiting,
    BrakeNoWindow,
    BrakeMissing(BrakeWindow),
    // "Notifications", which opens as a submenu, saying whether the tab is
    // snoozed now: watching its output, then snoozing it (ui/snooze.rs),
    // each snooze by its place in attention::SNOOZES, until you open it,
    // and none.
    NotifyMenu(bool),
    SnoozeFor(usize),
    SnoozeOpened,
    SnoozeOff,
    // Watching the tab's output for some text (ui/watch.rs), saying whether
    // it is watched now, and stopping.
    Watch(bool),
    Unwatch,
    // The modes a program that crashed left the terminal in, put back
    // (Screen::reset_modes).
    ResetTerminal,
    // Saved prompts (ui/prompts.rs): the tab menu's line that opens them as
    // a submenu; then each by its place in the list, what the list says
    // when it is empty, and the settings where they are kept.
    PromptsMenu,
    PromptAt(usize),
    PromptsNone,
    PromptsManage,
    // Split view (ui/panes.rs). A tab on screen splits its pane and picks
    // what goes beside it, down or not; a tab off screen comes in beside
    // the focused pane itself.
    SplitHere(bool),
    ShowBeside(bool),
    // Swapping with each other pane, by place.
    SwapWith(usize),
    // Shows the pane alone, or with true every pane again.
    Zoom(bool),
    ClosePane,
    // "View", which opens as a submenu: the split (ui/panes.rs) and
    // resetting the terminal.
    ViewMenu,
    // "Working Folder", which opens as a submenu: the tab's folder on
    // disk, opened, copied, and its worktrees.
    DiskMenu,
    // Workspaces (ui/workspaces.rs), under "Move": each other one by its
    // place in the list, and a new one.
    SpaceTo(usize),
    SpaceNew,
    // The tab's account (ui/account_menu.rs), which opens as a submenu:
    // the account it is on, then for a tab stopped off its session's
    // account resuming there, then going on with its session on each other
    // account of its agent (by place in Kennel::others_for), or for a tab
    // that never ran starting there, a new tab on each, changing the
    // account its folder or workspace gives, and following that again.
    AccountMenu,
    AccountOn(u64),
    ResumeOn(u64),
    ContinueOn(u64, usize),
    RunOn(u64, usize),
    NewTabOn(u64, usize),
    AccountPlace(u64),
    FollowPlace(u64),
}

// The narrowest a menu is drawn, and a submenu, which holds shorter lines
// (folder names, durations, accounts): room for a 14 px label, its key
// on the right and the space between.
pub(super) const MENU_WIDTH: f32 = 256.;
const SUB_WIDTH: f32 = 224.;
// The tab menu's brake item, which the brake tip names (onboarding.rs).
pub(super) const SET_A_BRAKE: &str = "Set a Brake";
// The widest they grow to fit their lines, which cut off past it: an
// earlier session's title and age would otherwise run the submenu off the
// window (see sub_side).
const MENU_MAX: f32 = 480.;
const SUB_MAX: f32 = 480.;
// The narrowest a submenu is squeezed to where neither side has room, so
// it still reads, even if it then crosses the window's edge.
const SUB_MIN: f32 = 120.;
// Between the submenu and the window's edge.
const SUB_CLEAR: f32 = 16.;
// A separator: the hairline and 4 px above and below it.
const SEPARATOR: f32 = 1. + 2. * S4;

impl Item {
    // In the submenu a folder is just its name.
    fn label(self, kennel: &Kennel, sub: bool) -> String {
        let folder = |i: usize| kennel.folders.get(i).map_or("", |f| f.name.as_str());
        // In the submenu, a folder inside another sits in under it.
        let inset = |i: usize| "  ".repeat(kennel.folders.get(i).map_or(0, |_| kennel.depth(i)));
        match self {
            Item::Rename => "Rename".into(),
            Item::CompareRace => "Compare".into(),
            Item::TidyRace => "Remove the Other Worktrees…".into(),
            Item::Sleep => "Sleep".into(),
            Item::Wake => "Wake".into(),
            Item::NewSession => "Start a New Session".into(),
            Item::MoveUp | Item::FolderUp => "Move Up".into(),
            Item::MoveDown | Item::FolderDown => "Move Down".into(),
            Item::MoveTo(i) if sub => format!("{}{}", inset(i), fit(folder(i), 24)),
            Item::MoveTo(i) => format!("Move to {}", fit(folder(i), 24)),
            Item::MoveToNew if sub => "New Folder…".into(),
            Item::MoveToNew => "Move to a New Folder…".into(),
            Item::MoveMenu => "Move".into(),
            Item::TakeOut => "Take Out of the Folder".into(),
            Item::Timeline => "Undo Changes…".into(),
            Item::HandOff => "Continue In…".into(),
            Item::SessionMenu => "Session".into(),
            // The session's own title, with when it ended and its turns
            // beside it (earlier_lines).
            Item::EarlierAt(_) => String::new(),
            Item::EarlierFork(false) => "Fork Instead".into(),
            Item::EarlierFork(true) => "Resume Instead".into(),
            Item::EarlierReading => "Reading…".into(),
            Item::EarlierNone => "No earlier sessions".into(),
            Item::PromptsMenu => "Type a Saved Prompt".into(),
            // The prompt itself (prompt_lines).
            Item::PromptAt(_) => String::new(),
            Item::PromptsNone => "No saved prompts".into(),
            Item::PromptsManage => "Edit Saved Prompts…".into(),
            Item::CopyAnswer => "Copy Last Answer".into(),
            Item::OpenInEditor => "Open in Editor".into(),
            Item::OpenFolder => crate::platform::show_folder(crate::platform::SYSTEM)
                .unwrap_or("Open Folder")
                .into(),
            Item::CopyPath => "Copy Folder Path".into(),
            Item::CopyResume => "Copy Resume Command".into(),
            Item::NewWorktreeTab => "New Tab in a Worktree…".into(),
            Item::RemoveWorktree => "Remove Worktree…".into(),
            Item::Close => "Close Tab".into(),
            Item::NewTabHere => "New Tab in This Folder…".into(),
            Item::NewTab => "New Tab…".into(),
            Item::NewFolder => "New Folder".into(),
            Item::Account => "Account…".into(),
            Item::Environment => "Folder Environment…".into(),
            Item::Fold => "Collapse".into(),
            Item::Unfold => "Expand".into(),
            Item::DeleteFolder => "Delete Folder, Keep Its Tabs".into(),
            Item::SaveSet => "Save Tabs as a Set…".into(),
            Item::DeleteSet => "Delete Set…".into(),
            Item::AddNote => "Add a Note…".into(),
            Item::EditNote => "Edit the Note…".into(),
            Item::Pin => "Pin to the Top".into(),
            Item::Unpin => "Unpin".into(),
            Item::SleepTabs(n) => format!("Sleep {}", tabs(n)),
            Item::WakeTabs(n) => format!("Wake {}", tabs(n)),
            Item::CloseTabs(n) => format!("Close {}", tabs(n)),
            Item::OpenFile => "Open".into(),
            Item::RevealFile => crate::platform::show_file(crate::platform::SYSTEM).into(),
            Item::WhoWrote => "Who Wrote This?".into(),
            Item::CopyFilePath => "Copy Path".into(),
            Item::BrakeMenu(None) => SET_A_BRAKE.into(),
            Item::BrakeMenu(Some(brake)) => brake::menu_label(brake),
            Item::BrakeAt(Brake { at, window }) => {
                format!("Stop at {at}% of My {} Window", brake::window_title(window))
            }
            Item::BrakeOff => "No Brake".into(),
            Item::BrakeWaiting => "Brakes show once this account's limits are known".into(),
            Item::BrakeNoWindow => "This account has no 5-hour or weekly window".into(),
            Item::BrakeMissing(window) => format!("Can't stop it: {}", brake::missing(window)),
            Item::NotifyMenu(_) => "Notifications".into(),
            Item::SnoozeFor(i) => match attention::SNOOZES.get(i).map(|d| d.as_secs() / 60) {
                Some(60) => "Snooze for 1 Hour".into(),
                Some(minutes) => format!("Snooze for {minutes} Minutes"),
                None => String::new(),
            },
            Item::SnoozeOpened => "Snooze Until I Open It".into(),
            Item::SnoozeOff => "Stop Snoozing".into(),
            Item::Watch(false) => "Notify Me When It Prints…".into(),
            Item::Watch(true) => "Change What It Watches For…".into(),
            Item::Unwatch => "Stop Watching".into(),
            Item::ResetTerminal => "Reset Terminal".into(),
            Item::SplitHere(false) => "Split Right…".into(),
            Item::SplitHere(true) => "Split Down…".into(),
            Item::ShowBeside(false) => "Show to the Right".into(),
            Item::ShowBeside(true) => "Show Below".into(),
            Item::SwapWith(place) => {
                let name = (kennel.shown())
                    .and_then(|l| l.shown.get(place).copied())
                    .map(|i| kennel.tabs[i].name())
                    .unwrap_or_default();
                format!("Swap with {}", fit(&name, 24))
            }
            Item::Zoom(false) => "Show Only This Pane".into(),
            Item::Zoom(true) => "Show Every Pane".into(),
            Item::ClosePane => "Close Pane".into(),
            Item::ViewMenu => "View".into(),
            Item::DiskMenu => "Working Folder".into(),
            // One on another account says which.
            Item::SpaceTo(i) => {
                let name = kennel.spaces.get(i).map_or("", |s| s.name.as_str());
                match kennel.space_account_name(i) {
                    Some(account) => format!("{} · {}", fit(name, 24), fit(&account, 16)),
                    None => fit(name, 24),
                }
            }
            Item::SpaceNew if sub => "New Workspace…".into(),
            Item::SpaceNew => "Move to a New Workspace…".into(),
            Item::AccountMenu => "Account".into(),
            Item::AccountOn(id) => match kennel.by_id(id).and_then(|t| kennel.tab_account(t)) {
                Some(label) => format!("On {}", fit(&label.name, 24)),
                None => "On this account".into(),
            },
            Item::ContinueOn(id, i) => format!("Continue on {}", other_name(kennel, id, i)),
            Item::RunOn(id, i) => format!("Run on {}", other_name(kennel, id, i)),
            Item::ResumeOn(id) => match kennel.resume_account(id) {
                Some(other) => format!("Resume on {}", fit(&other.name, 24)),
                None => "Resume on Its Account".into(),
            },
            Item::NewTabOn(id, i) => format!("New Tab on {}", other_name(kennel, id, i)),
            Item::AccountPlace(id) => {
                let source = (kennel.by_id(id)).map(|t| super::account_menu::source(kennel, t));
                let name = (source.as_ref())
                    .map(|s| super::account_menu::source_name(kennel, s))
                    .unwrap_or_default();
                match source {
                    Some(super::account_menu::Source::Folder(_)) => {
                        format!("Move {name} to Another Account…")
                    }
                    _ => format!("Put {name} on Another Account…"),
                }
            }
            Item::FollowPlace(id) => {
                let name = (kennel.by_id(id))
                    .and_then(|t| t.spec.folder.as_deref())
                    .and_then(|f| kennel.folder(f))
                    .map(|f| fit(&f.name, 20))
                    .or_else(|| kennel.spaces.get(kennel.space).map(|s| fit(&s.name, 20)))
                    .unwrap_or_default();
                format!("Follow {name}'s Account")
            }
        }
    }

    // The lines that open a submenu instead of acting.
    fn opens_sub(self) -> bool {
        matches!(
            self,
            Item::MoveMenu
                | Item::BrakeMenu(_)
                | Item::NotifyMenu(_)
                | Item::SessionMenu
                | Item::PromptsMenu
                | Item::ViewMenu
                | Item::DiskMenu
                | Item::AccountMenu
        )
    }

    // The key that does the same, or "".
    fn keys(self) -> String {
        let id = match self {
            Item::Rename => "rename-tab",
            Item::Sleep | Item::SleepTabs(_) => "sleep-tab",
            Item::Wake | Item::WakeTabs(_) => "wake-tab",
            Item::MoveUp => "move-tab-up",
            Item::MoveDown => "move-tab-down",
            Item::Close | Item::CloseTabs(_) => "close-tab",
            Item::AddNote | Item::EditNote => "note-tab",
            Item::Timeline => "timeline",
            Item::HandOff => "hand-off",
            // The key snoozes for the first time, then steps on.
            Item::SnoozeFor(0) => "snooze-tab",
            Item::CopyAnswer => "copy-answer",
            Item::Watch(_) => "watch-tab",
            Item::ResetTerminal => "reset-terminal",
            Item::PromptsMenu => "saved-prompts",
            Item::OpenInEditor => "open-in-editor",
            Item::SplitHere(_) => "split-pane",
            Item::Zoom(_) => "zoom-pane",
            Item::ClosePane => "close-pane",
            Item::AccountMenu => "switch-account",
            Item::NewTab => "new-tab",
            Item::NewFolder => "new-folder",
            _ => return String::new(),
        };
        keys::key(id)
    }

    fn icon(self) -> &'static str {
        match self {
            Item::Rename => assets::PENCIL,
            Item::Sleep | Item::SleepTabs(_) => "icons/moon.svg",
            Item::Wake | Item::WakeTabs(_) => "icons/play.svg",
            Item::NewSession => "icons/rotate-cw.svg",
            Item::MoveUp | Item::FolderUp => "icons/arrow-up.svg",
            Item::MoveDown | Item::FolderDown => "icons/arrow-down.svg",
            Item::MoveTo(_) | Item::MoveMenu => "icons/folder.svg",
            Item::MoveToNew => assets::FOLDER_PLUS,
            Item::TakeOut => assets::FOLDER_OUTPUT,
            Item::Timeline => super::timeline::ICON,
            Item::HandOff => "icons/arrow-right.svg",
            Item::SessionMenu | Item::EarlierReading | Item::EarlierNone => assets::HISTORY,
            Item::EarlierAt(_) => "icons/rotate-cw.svg",
            Item::EarlierFork(false) => assets::GIT_BRANCH,
            Item::EarlierFork(true) => "icons/rotate-cw.svg",
            Item::CopyAnswer => "icons/copy.svg",
            Item::OpenInEditor => assets::CODE,
            Item::OpenFolder | Item::RevealFile => "icons/folder-open.svg",
            Item::CopyPath => "icons/copy.svg",
            Item::CopyResume => "icons/square-terminal.svg",
            Item::NewWorktreeTab | Item::CompareRace => assets::GIT_BRANCH,
            Item::TidyRace => assets::TRASH,
            Item::RemoveWorktree | Item::DeleteFolder | Item::DeleteSet => assets::TRASH,
            Item::SaveSet => assets::LIST_CHECKS,
            Item::Close | Item::CloseTabs(_) => "icons/close.svg",
            Item::NewTabHere | Item::NewTab => "icons/plus.svg",
            Item::NewFolder => assets::FOLDER_PLUS,
            Item::Account => assets::USER,
            Item::Environment => "icons/settings-2.svg",
            Item::Fold => "icons/chevron-up.svg",
            Item::Unfold => "icons/chevron-down.svg",
            Item::AddNote | Item::EditNote => assets::NOTE,
            Item::Pin => assets::PIN,
            Item::Unpin => assets::PIN_OFF,
            Item::OpenFile => "icons/file.svg",
            Item::WhoWrote => assets::HISTORY,
            Item::CopyFilePath => "icons/copy.svg",
            Item::BrakeMenu(_)
            | Item::BrakeAt(_)
            | Item::BrakeWaiting
            | Item::BrakeNoWindow
            | Item::BrakeMissing(_) => "icons/pause.svg",
            Item::BrakeOff => "icons/play.svg",
            Item::SnoozeFor(_) | Item::SnoozeOpened => "icons/alarm-clock.svg",
            Item::NotifyMenu(_) => "icons/bell.svg",
            Item::ViewMenu => "icons/panel-right.svg",
            Item::DiskMenu => "icons/folder-open.svg",
            Item::SnoozeOff => "icons/alarm-clock-off.svg",
            Item::Watch(_) => super::watch::EYE,
            Item::Unwatch => super::watch::EYE_OFF,
            Item::ResetTerminal => "icons/rotate-ccw.svg",
            Item::PromptsMenu | Item::PromptAt(_) | Item::PromptsNone => super::prompts::ICON,
            Item::PromptsManage => "icons/settings-2.svg",
            Item::SplitHere(false) | Item::ShowBeside(false) => "icons/panel-right.svg",
            Item::SplitHere(true) | Item::ShowBeside(true) => "icons/panel-bottom.svg",
            Item::SwapWith(_) => "icons/replace.svg",
            Item::Zoom(false) => "icons/maximize.svg",
            Item::Zoom(true) => "icons/minimize.svg",
            Item::ClosePane => "icons/close.svg",
            Item::SpaceTo(_) => super::workspaces::ICON,
            Item::SpaceNew => "icons/plus.svg",
            Item::AccountMenu | Item::AccountPlace(_) => assets::USER,
            Item::AccountOn(_) => "icons/check.svg",
            Item::ContinueOn(..) => "icons/arrow-right.svg",
            Item::RunOn(..) | Item::ResumeOn(_) => "icons/play.svg",
            Item::NewTabOn(..) => "icons/plus.svg",
            Item::FollowPlace(_) => "icons/folder.svg",
        }
    }

    // Said in place of the key on a line that is greyed out, when why is
    // not plain from the menu itself.
    fn why_off(self) -> &'static str {
        match self {
            Item::CopyAnswer => super::answer::ONLY,
            _ => "",
        }
    }

    // A line that says where things stand rather than offering to change
    // it, like the account a tab is on: never picked, but read in full,
    // not greyed out as a line that can't be used now.
    fn says_where(self) -> bool {
        matches!(
            self,
            Item::AccountOn(_) | Item::BrakeWaiting | Item::BrakeNoWindow | Item::BrakeMissing(_)
        )
    }

    fn danger(self) -> bool {
        matches!(
            self,
            Item::Close
                | Item::CloseTabs(_)
                | Item::DeleteFolder
                | Item::RemoveWorktree
                | Item::DeleteSet
        )
    }
}

// The name of the account at `i` of the tab's others.
fn other_name(kennel: &Kennel, id: u64, i: usize) -> String {
    (kennel.by_id(id))
        .and_then(|t| kennel.others_for(t).into_iter().nth(i))
        .map_or_else(String::new, |o| fit(&o.name, 24))
}

// The account submenu: where the tab is, then each other account of its
// agent to go on with its session on (or to start on, for a tab that
// never ran), then a new tab on each, then where its account comes from.
fn account_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let tab = &kennel.tabs[index];
    let id = tab.id;
    let others = kennel.others_for(tab);
    let mut entries: Vec<Entry> = vec![Some((Item::AccountOn(id), false)), None];
    // A tab stopped off its session's account resumes there, so a new
    // session from a brief isn't offered for that one.
    let resume = kennel.resume_account(id).map(|o| o.dir);
    if resume.is_some() {
        entries.push(Some((Item::ResumeOn(id), true)));
    }
    let continues = super::account_menu::continues(tab);
    for (i, other) in others.iter().enumerate() {
        if resume
            .as_deref()
            .is_some_and(|d| kennel::platform::same_path(d, &other.dir))
        {
            continue;
        }
        let item = match continues {
            true => Item::ContinueOn(id, i),
            false => Item::RunOn(id, i),
        };
        entries.push(Some((item, true)));
    }
    entries.push(None);
    for i in 0..others.len() {
        entries.push(Some((Item::NewTabOn(id, i), true)));
    }
    entries.push(None);
    match super::account_menu::source(kennel, tab) {
        super::account_menu::Source::Own => entries.push(Some((Item::FollowPlace(id), true))),
        _ => entries.push(Some((Item::AccountPlace(id), true))),
    }
    entries
}

// "1 Tab", "3 Tabs", in the menu's Title Case.
fn tabs(n: usize) -> String {
    match n {
        1 => "1 Tab".into(),
        n => format!("{n} Tabs"),
    }
}

// None is a separator.
type Entry = Option<(Item, bool)>;

// The top level keeps to what a tab is right clicked for, about a dozen
// lines in four groups: the tab itself, its agent, what it may do on its
// own, and where it sits. The rarer lines wait in the submenus. `undo` is
// whether undo keeps copies (Prefs::undo).
fn tab_entries(kennel: &Kennel, index: usize, undo: bool) -> Vec<Entry> {
    let tab = &kennel.tabs[index];
    let toggle = if tab.awake() { Item::Sleep } else { Item::Wake };
    let note = match tab.spec.note {
        Some(_) => Item::EditNote,
        None => Item::AddNote,
    };
    let mut entries = vec![
        Some((Item::Rename, true)),
        Some((note, true)),
        Some((toggle, true)),
    ];
    // Waking an agent's tab always resumes, which a CLI with nothing to
    // resume in that folder may refuse; this is the way out.
    if tab.spec.agent.is_some() && resumes(kennel, tab) && !tab.awake() {
        entries.push(Some((Item::NewSession, true)));
    }
    entries.push(None);
    // An agent of your own may run claude or codex, but kennel can't tell
    // which session is its.
    if !tab.spec.is_shell() {
        entries.push(Some((Item::CopyAnswer, launch::takes_task(&tab.spec))));
    }
    if tab.running() {
        entries.push(Some((Item::PromptsMenu, true)));
    }
    if !session_entries(kennel, index, false).is_empty() {
        entries.push(Some((Item::SessionMenu, true)));
    }
    if launch::takes_task(&tab.spec) && super::account_menu::has_menu(kennel, tab) {
        entries.push(Some((Item::AccountMenu, true)));
    }
    entries.push(None);
    // Only claude and codex write the token counts a brake reads.
    if launch::takes_task(&tab.spec) {
        entries.push(Some((Item::BrakeMenu(tab.spec.brake), true)));
    }
    // Only a running tab has anything to say, or a snooze to end.
    let snoozed = kennel.nudges.snoozed(tab.id, SystemTime::now()).is_some();
    if tab.running() || snoozed {
        entries.push(Some((Item::NotifyMenu(snoozed), true)));
    }
    entries.push(None);
    if !view_entries(kennel, index).is_empty() {
        entries.push(Some((Item::ViewMenu, true)));
    }
    // Undo where it keeps copies: a shell's folder is never copied, and
    // with undo off no new copy is kept. Copies kept before it went off
    // stay on disk, and its key still opens the timeline, which lists and
    // restores them; reading the store to know whether a folder has any is
    // too slow for a menu that opens on a press.
    if undo && !tab.spec.is_shell() {
        entries.push(Some((Item::Timeline, true)));
    }
    entries.extend([
        Some((Item::MoveMenu, true)),
        Some((Item::DiskMenu, true)),
        None,
        Some((Item::Close, true)),
    ]);
    tidy(entries)
}

// Whether the tab has a session to resume: never a shell, and an agent
// only with a resume command or the id of its session.
fn resumes(kennel: &Kennel, tab: &Tab) -> bool {
    match tab.spec.agent.as_deref() {
        Some(name) => kennel
            .agent(name)
            .is_some_and(|a| a.resumes(tab.spec.session.as_deref())),
        None => !tab.spec.is_shell(),
    }
}

// No separator first, last or twice in a row, where a group had nothing.
fn tidy(entries: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::with_capacity(entries.len());
    for entry in entries {
        if entry.is_none() && out.last().is_none_or(|e| e.is_none()) {
            continue;
        }
        out.push(entry);
    }
    if out.last().is_some_and(|e| e.is_none()) {
        out.pop();
    }
    out
}

// The session submenu: going on with it in another agent or account, the
// command that resumes it elsewhere, then a claude tab's sessions before
// its /clears. Empty for a tab with none of these, a shell's.
fn session_entries(kennel: &Kennel, index: usize, fork: bool) -> Vec<Entry> {
    let tab = &kennel.tabs[index];
    let mut entries = Vec::new();
    // Only claude and codex write the transcript a session is handed on
    // with, once it has a session.
    if launch::takes_task(&tab.spec) {
        entries.push(Some((Item::HandOff, tab.spec.session.is_some())));
    }
    if resumes(kennel, tab) {
        entries.push(Some((Item::CopyResume, true)));
    }
    // Claude only: codex writes no record of a /clear to walk back.
    if kennel.has_earlier(index) {
        entries.push(None);
        entries.extend(earlier_entries(kennel, index, fork));
    }
    tidy(entries)
}

// The notifications submenu: watching the tab's output for some text,
// which only a running program prints, then each snooze, and none when
// the tab has one.
fn notify_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let tab = &kennel.tabs[index];
    let mut entries = Vec::new();
    if tab.running() {
        let watched = tab.watching().is_some();
        entries.push(Some((Item::Watch(watched), true)));
        if watched {
            entries.push(Some((Item::Unwatch, true)));
        }
        entries.push(None);
    }
    let snoozed = kennel.nudges.snoozed(tab.id, SystemTime::now()).is_some();
    entries.extend((0..attention::SNOOZES.len()).map(|i| Some((Item::SnoozeFor(i), true))));
    entries.push(Some((Item::SnoozeOpened, true)));
    if snoozed {
        entries.extend([None, Some((Item::SnoozeOff, true))]);
    }
    entries
}

// The view submenu: what the tab can do in the split, then, for a tab a
// program left with the mouse captured, no cursor or box corners for
// letters, putting the terminal back.
fn view_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let mut entries = pane_entries(kennel, index);
    if kennel.tabs[index].running() {
        entries.extend([None, Some((Item::ResetTerminal, true))]);
    }
    tidy(entries)
}

// What a tab can do in the split: its pane's lines while it is on screen,
// or coming in beside the focused pane while it is not. A split that
// would break a limit is not offered.
fn pane_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let Some(layout) = kennel.shown() else {
        return Vec::new();
    };
    let can_split = |at: usize, side: Side| layout.clone().split(at, side, usize::MAX).is_some();
    let sides = [(false, Side::Right), (true, Side::Down)];
    let mut out = Vec::new();
    match kennel.place_of(index) {
        Some(place) => {
            let more = kennel.any_off_screen();
            for (down, side) in sides {
                if more && can_split(place, side) {
                    out.push(Some((Item::SplitHere(down), true)));
                }
            }
            if layout.places() > 1 {
                out.push(None);
                out.extend(swap_entries(kennel, index));
                out.extend([
                    None,
                    Some((Item::Zoom(kennel.zoomed), true)),
                    Some((Item::ClosePane, true)),
                ]);
            }
        }
        None if kennel.space_of(index) == kennel.space => {
            for (down, side) in sides {
                if can_split(kennel.focused_place(), side) {
                    out.push(Some((Item::ShowBeside(down), true)));
                }
            }
        }
        None => {}
    }
    out
}

// The other panes, to swap with.
fn swap_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let places = kennel.places();
    let at = kennel.place_of(index);
    (0..places)
        .filter(|&p| Some(p) != at)
        .map(|p| Some((Item::SwapWith(p), true)))
        .collect()
}

// `there` is whether the tab's folder is there, looked at once as the menu
// opens (Menu::there), not on every draw: a folder on a network or a disk
// asleep can take a while to answer.
//
// The working folder submenu: the tab's folder in your editor and the
// file manager, its path, and its worktrees. Only for a folder in a git
// checkout that isn't a submodule a new worktree, and removing only for
// one made with `git worktree add`, while nothing runs in it.
fn disk_entries(kennel: &Kennel, index: usize, branches: &Branches, there: bool) -> Vec<Entry> {
    let tab = &kennel.tabs[index];
    let mut entries = vec![
        Some((Item::OpenInEditor, there)),
        Some((Item::OpenFolder, there)),
        Some((Item::CopyPath, true)),
    ];
    let place = branches.of(tab);
    if place.is_some_and(|p| !p.submodule) {
        let removing = branches.removing(&tab.spec.cwd);
        entries.extend([None, Some((Item::NewWorktreeTab, !removing))]);
    }
    if let Some(worktree) = place.and_then(|p| p.worktree.as_ref()) {
        let busy = branches.removing(&worktree.top)
            || kennel
                .tabs
                .iter()
                .any(|t| t.awake() && t.spec.cwd.starts_with(&worktree.top));
        entries.push(Some((Item::RemoveWorktree, !busy)));
    }
    entries
}

// The move submenu: pinning the tab and stepping it up or down, then the
// folders it can go in, and the other workspaces.
fn tab_moves(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let tab = &kennel.tabs[index];
    let pin = if tab.spec.pinned {
        Item::Unpin
    } else {
        Item::Pin
    };
    let mut entries = vec![
        Some((pin, true)),
        Some((Item::MoveUp, kennel.can_move(index, false))),
        Some((Item::MoveDown, kennel.can_move(index, true))),
        None,
    ];
    entries.extend(move_entries(kennel, index));
    entries.push(Some((Item::MoveToNew, true)));
    if tab.spec.folder.is_some() && !tab.spec.pinned {
        entries.push(Some((Item::TakeOut, true)));
    }
    entries.push(None);
    entries.extend(space_entries(kennel));
    entries
}

// The folders a tab can move into: every one but its own, in the
// sidebar's order.
fn move_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let current = kennel.tabs[index].spec.folder.as_deref();
    in_order(kennel)
        .filter(|&i| Some(kennel.folders[i].id.as_str()) != current)
        .map(|i| Some((Item::MoveTo(i), true)))
        .collect()
}

// Every folder of the workspace on screen, by its place in the folder
// list, as the sidebar shows them.
pub(super) fn in_order(kennel: &Kennel) -> impl Iterator<Item = usize> {
    let here = |i: &usize| {
        kennel::spaces::folder_space(&kennel.spaces, &kennel.folders, *i) == kennel.space
    };
    folders::outline(&kennel.folders)
        .into_iter()
        .filter_map(|slot| match slot {
            Slot::Header(i) => Some(i),
            Slot::Tabs(_) => None,
        })
        .filter(here)
}

// The other workspaces, in the switcher's order, then a new one.
fn space_entries(kennel: &Kennel) -> Vec<Entry> {
    let mut entries: Vec<Entry> = (0..kennel.spaces.len())
        .filter(|&s| s != kennel.space)
        .map(|s| Some((Item::SpaceTo(s), true)))
        .collect();
    entries.push(Some((Item::SpaceNew, true)));
    entries
}

// Each share the brake can stop a tab at, in each window its account
// reports (`windows`, none until kennel has its figures), the one it has
// left out, then none when it has one. A brake on a window the account
// doesn't report comes first, saying it can't stop the tab.
fn brake_entries(now: Option<Brake>, windows: Option<&[BrakeWindow]>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let missing = now.filter(|b| windows.is_some_and(|w| !w.contains(&b.window)));
    if let Some(brake) = missing {
        entries.extend([Some((Item::BrakeMissing(brake.window), false)), None]);
    }
    match windows {
        None => entries.push(Some((Item::BrakeWaiting, false))),
        Some([]) => entries.push(Some((Item::BrakeNoWindow, false))),
        Some(windows) => {
            for (i, &window) in windows.iter().enumerate() {
                if i > 0 {
                    entries.push(None);
                }
                entries.extend(
                    brake::CHOICES
                        .iter()
                        .map(|&at| Brake { at, window })
                        .filter(|&brake| Some(brake) != now)
                        .map(|brake| Some((Item::BrakeAt(brake), true))),
                );
            }
        }
    }
    if now.is_some() {
        entries.extend([None, Some((Item::BrakeOff, true))]);
    }
    entries
}

// The tab's sessions before its /clears, newest first, then the line that
// turns picking one into forking it; or what it says while they are read,
// or that there are none.
fn earlier_entries(kennel: &Kennel, index: usize, fork: bool) -> Vec<Entry> {
    match kennel.earlier(index) {
        None => vec![Some((Item::EarlierReading, false))],
        Some([]) => vec![Some((Item::EarlierNone, false))],
        Some(list) => {
            let mut entries: Vec<Entry> = (0..list.len())
                .map(|i| Some((Item::EarlierAt(i), true)))
                .collect();
            entries.extend([None, Some((Item::EarlierFork(fork), true))]);
            entries
        }
    }
}

// Each saved prompt, or that there are none, then the settings that keep
// them.
fn prompt_entries(prompts: &[SavedPrompt]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = (0..prompts.len())
        .map(|i| Some((Item::PromptAt(i), true)))
        .collect();
    if entries.is_empty() {
        entries.push(Some((Item::PromptsNone, false)));
    }
    entries.extend([None, Some((Item::PromptsManage, true))]);
    entries
}

// The menu for several picked tabs: only what makes sense for all of them
// at once, each line saying how many it acts on.
fn picked_entries(kennel: &Kennel, ids: &[u64]) -> Vec<Entry> {
    let tabs: Vec<&Tab> = ids.iter().filter_map(|&id| kennel.by_id(id)).collect();
    let running = tabs.iter().filter(|t| t.awake()).count();
    let mut entries = Vec::new();
    if running > 0 {
        entries.push(Some((Item::SleepTabs(running), true)));
    }
    if running < tabs.len() {
        entries.push(Some((Item::WakeTabs(tabs.len() - running), true)));
    }
    entries.extend([
        None,
        Some((Item::MoveMenu, true)),
        None,
        Some((Item::CloseTabs(tabs.len()), true)),
    ]);
    entries
}

// Their move submenu: every folder but one that holds all of them
// already, then the other workspaces.
fn picked_moves(kennel: &Kennel, ids: &[u64]) -> Vec<Entry> {
    let holds_all = |folder: &str| {
        ids.iter()
            .filter_map(|&id| kennel.by_id(id))
            .all(|t| t.spec.folder.as_deref() == Some(folder) && !t.spec.pinned)
    };
    let mut entries: Vec<Entry> = in_order(kennel)
        .filter(|&i| !holds_all(&kennel.folders[i].id))
        .map(|i| Some((Item::MoveTo(i), true)))
        .collect();
    entries.push(Some((Item::MoveToNew, true)));
    if ids
        .iter()
        .filter_map(|&id| kennel.by_id(id))
        .any(|t| t.spec.folder.is_some() && !t.spec.pinned)
    {
        entries.push(Some((Item::TakeOut, true)));
    }
    entries.push(None);
    entries.extend(space_entries(kennel));
    entries
}

fn folder_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let folder = &kennel.folders[index];
    let fold = if folder.collapsed {
        Item::Unfold
    } else {
        Item::Fold
    };
    let mut entries = Vec::new();
    if let Some(race) = &folder.race {
        entries.push(Some((Item::CompareRace, true)));
        if race.kept.is_some() {
            entries.push(Some((Item::TidyRace, true)));
        }
        entries.push(None);
    }
    entries.extend([
        Some((Item::NewTabHere, true)),
        Some((Item::Rename, true)),
        Some((fold, true)),
        None,
        Some((Item::Account, true)),
        Some((Item::Environment, true)),
        None,
        Some((Item::MoveMenu, true)),
    ]);
    // Saving the folder's tabs as a set goes with moving the folder, not
    // in a group of one between two separators.
    let has_tabs = kennel.in_folder(&folder.id).next().is_some();
    entries.push(Some((Item::SaveSet, has_tabs)));
    if sets::find(&kennel.sets, &folder.name).is_some() {
        entries.push(Some((Item::DeleteSet, true)));
    }
    entries.extend([None, Some((Item::DeleteFolder, true))]);
    entries
}

// A folder's move submenu: up and down among its neighbours, out of the
// folder it sits in, then the other workspaces.
fn folder_moves(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let id = &kennel.folders[index].id;
    let mut entries = vec![
        Some((Item::FolderUp, kennel.folder_step(id, false).is_some())),
        Some((Item::FolderDown, kennel.folder_step(id, true).is_some())),
    ];
    if kennel.folder_out(id).is_some() {
        entries.push(Some((Item::TakeOut, true)));
    }
    entries.push(None);
    entries.extend(space_entries(kennel));
    entries
}

#[derive(Clone)]
enum Target {
    Tab(u64),
    // The selection, in sidebar order.
    Tabs(Vec<u64>),
    Folder(String),
    // A file path the tab printed, from a right click on it.
    File(u64, Place),
    // The tab's saved prompts on their own, from their key.
    Prompts(u64),
    // What the sidebar's + button makes, from a right click on it.
    New,
}

fn new_entries() -> Vec<Entry> {
    vec![Some((Item::NewTab, true)), Some((Item::NewFolder, true))]
}

fn file_entries() -> Vec<Entry> {
    vec![
        Some((Item::OpenFile, true)),
        Some((Item::RevealFile, true)),
        Some((Item::WhoWrote, true)),
        None,
        Some((Item::CopyFilePath, true)),
    ]
}

// The menu for one tab or folder, from a right click on its row or the pane
// header's more button. It acts on that tab, which need not be the active one.
pub struct Menu {
    target: Target,
    position: Point<Pixels>,
    // Which of the menu's corners sits at `position`: its top left at the
    // pointer, or its top right under the button it hangs from.
    anchor: Anchor,
    selected: Option<usize>,
    // "move to" or the brake opened (`sub_of`), and the line highlighted
    // in it.
    sub_open: bool,
    sub_of: Item,
    sub_selected: Option<usize>,
    // The pointer on its way from "move to" to the submenu may cross other
    // lines; they leave the submenu open (see heading_for_sub). Where the
    // pointer last was over "move to", the submenu as last drawn, and the
    // line being crossed, which takes the highlight if the pointer rests on
    // it for AIM_GRACE.
    aim_from: Option<Point<Pixels>>,
    sub_bounds: SubBounds,
    crossing: Option<usize>,
    _rest: Task<()>,
    // "Fork Instead" was picked under "Session": its earlier sessions fork.
    earlier_fork: bool,
    // Reading the tab's earlier sessions, from when the menu opened
    // (Workspace::read_earlier).
    _earlier: Task<()>,
    // The saved prompts as they were when the menu opened (open_overlay).
    pub(super) prompts: Vec<SavedPrompt>,
    // Whether undo keeps copies, as the settings said when the menu opened
    // (open_overlay): a tab's menu offers "Undo Changes…" only then.
    pub(super) undo: bool,
    // The windows the tab's account reports, which its brake can go by,
    // as kennel knew them when the menu opened (open_overlay); None until
    // it has the account's figures.
    pub(super) brake_windows: Option<Vec<BrakeWindow>>,
    // Whether the tab's folder is there (tab_entries).
    there: OnceCell<bool>,
    // The press that opened it, until its button goes up: let go over a
    // line after dragging there, and the line acts, as in a native menu.
    opened_by: Option<(MouseButton, Point<Pixels>)>,
}

// How far the pointer has to move from the press that opened a menu before
// letting go acts on the line under it. Less is a click that leaves the
// menu open, as a press and release on the spot does in a native menu.
const DRAG_SLOP: f32 = 4.;

fn dragged(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
    dx.hypot(dy) > DRAG_SLOP
}

// Where the open submenu was drawn, noted after layout (draw_menu).
type SubBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

// How long the pointer may rest on a line it is crossing before that line
// takes the highlight and the submenu closes.
const AIM_GRACE: Duration = Duration::from_millis(250);

impl Menu {
    // Which menu this is, for its entrance (overlay.rs): where it opened
    // and for what, so one opened somewhere else comes in again, and one
    // that only moves its highlight doesn't.
    pub(super) fn entrance(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        f32::from(self.position.x).to_bits().hash(&mut hash);
        f32::from(self.position.y).to_bits().hash(&mut hash);
        std::mem::discriminant(&self.target).hash(&mut hash);
        // Clear of the few small numbers the other surfaces use.
        hash.finish() | 1 << 63
    }

    pub fn new(tab: u64, position: Point<Pixels>) -> Menu {
        Menu::at(Target::Tab(tab), position)
    }

    // The tab's menu hanging from the button that opened it, as a native
    // pull-down does: right edges meeting, its top a little below the
    // button's bottom, whichever part of the button was clicked.
    pub fn under(tab: u64, button: Bounds<Pixels>) -> Menu {
        let position = point(button.right(), button.bottom() + px(S4));
        Menu {
            anchor: Anchor::TopRight,
            ..Menu::at(Target::Tab(tab), position)
        }
    }

    pub fn folder(id: String, position: Point<Pixels>) -> Menu {
        Menu::at(Target::Folder(id), position)
    }

    pub fn new_things(position: Point<Pixels>) -> Menu {
        Menu::at(Target::New, position)
    }

    pub fn file(tab: u64, place: Place, position: Point<Pixels>) -> Menu {
        Menu::at(Target::File(tab, place), position)
    }

    // The tab's menu with its account submenu open (ui/account_menu.rs):
    // the badge, the row's account and the switch-account key.
    pub fn account(tab: u64, position: Point<Pixels>, kennel: &Kennel, undo: bool) -> Menu {
        let mut menu = Menu {
            undo,
            ..Menu::new(tab, position)
        };
        let entries = (kennel.index_of(tab))
            .map(|i| tab_entries(kennel, i, undo))
            .unwrap_or_default();
        menu.selected = entries
            .iter()
            .position(|e| e.is_some_and(|(item, _)| item == Item::AccountMenu));
        menu.open_sub(Item::AccountMenu, kennel, &Branches::default());
        menu
    }

    // The saved prompts on their own, hanging from the pane's more button
    // as the tab's menu does, or at `position` when it isn't on screen.
    // The first one is highlighted, so enter types it.
    pub fn prompts(
        tab: u64,
        prompts: Vec<SavedPrompt>,
        button: Option<Bounds<Pixels>>,
        position: Point<Pixels>,
    ) -> Menu {
        let mut menu = match button {
            Some(button) => Menu {
                anchor: Anchor::TopRight,
                ..Menu::at(
                    Target::Prompts(tab),
                    point(button.right(), button.bottom() + px(S4)),
                )
            },
            None => Menu::at(Target::Prompts(tab), position),
        };
        menu.selected = next_usable(&prompt_entries(&prompts), None, 1);
        menu.prompts = prompts;
        menu
    }

    // A selection of one gets that tab's own menu.
    pub fn tabs(ids: Vec<u64>, position: Point<Pixels>) -> Menu {
        match ids[..] {
            [id] => Menu::new(id, position),
            _ => Menu::at(Target::Tabs(ids), position),
        }
    }

    fn at(target: Target, position: Point<Pixels>) -> Menu {
        Menu {
            target,
            position,
            anchor: Anchor::TopLeft,
            selected: None,
            sub_open: false,
            sub_of: Item::MoveMenu,
            sub_selected: None,
            aim_from: None,
            sub_bounds: Rc::default(),
            crossing: None,
            _rest: Task::ready(()),
            earlier_fork: false,
            _earlier: Task::ready(()),
            prompts: Vec::new(),
            undo: true,
            brake_windows: None,
            there: OnceCell::new(),
            opened_by: None,
        }
    }

    // Opened by a press of `button` at `at`, which a release can finish.
    pub fn pressed(self, button: MouseButton, at: Point<Pixels>) -> Menu {
        Menu {
            opened_by: Some((button, at)),
            ..self
        }
    }

    // The one tab its menu is for, if it is one tab's.
    pub(super) fn tab(&self) -> Option<u64> {
        match self.target {
            Target::Tab(id) => Some(id),
            _ => None,
        }
    }

    fn there(&self, kennel: &Kennel, index: usize) -> bool {
        *(self.there).get_or_init(|| kennel.tabs[index].spec.cwd.is_dir())
    }

    // Whether the pointer at `at` is inside the triangle between where it
    // left "move to" and the submenu's near edge: on its way there.
    fn heading_for_sub(&self, at: Point<Pixels>) -> bool {
        let (Some(from), Some(sub)) = (self.aim_from, self.sub_bounds.get()) else {
            return false;
        };
        let edge = if sub.center().x > from.x {
            sub.left()
        } else {
            sub.right()
        };
        in_triangle(at, from, point(edge, sub.top()), point(edge, sub.bottom()))
    }

    fn stop_crossing(&mut self) {
        self.crossing = None;
        self._rest = Task::ready(());
    }

    // "move to" opens its folders, and the brake its choices, with the
    // first one highlighted.
    fn open_sub(&mut self, of: Item, kennel: &Kennel, branches: &Branches) {
        self.sub_open = true;
        self.sub_of = of;
        let entries = self.sub_entries(kennel, branches);
        self.sub_selected = next_usable(&entries, None, 1);
    }

    // Right on "move to" or the brake opens it, like enter.
    pub fn open_sub_on_key(&mut self, kennel: &Kennel, branches: &Branches) -> bool {
        let entries = self.entries(kennel);
        let on = self
            .selected
            .and_then(|i| entries.get(i).copied().flatten())
            .map(|(item, _)| item)
            .filter(|item| item.opens_sub());
        let Some(item) = on.filter(|_| !self.sub_open) else {
            return false;
        };
        self.stop_crossing();
        self.open_sub(item, kennel, branches);
        true
    }

    fn entries(&self, kennel: &Kennel) -> Vec<Entry> {
        match &self.target {
            Target::Tab(id) => kennel
                .index_of(*id)
                .map(|index| tab_entries(kennel, index, self.undo)),
            Target::Tabs(ids) => Some(picked_entries(kennel, ids)),
            Target::Folder(id) => kennel
                .folder_index(id)
                .map(|index| folder_entries(kennel, index)),
            Target::File(..) => Some(file_entries()),
            Target::Prompts(_) => Some(prompt_entries(&self.prompts)),
            Target::New => Some(new_entries()),
        }
        .unwrap_or_default()
    }

    // The lines of the submenu that is open, or would open from `sub_of`.
    fn sub_entries(&self, kennel: &Kennel, branches: &Branches) -> Vec<Entry> {
        if let Item::BrakeMenu(now) = self.sub_of {
            return brake_entries(now, self.brake_windows.as_deref());
        }
        if self.sub_of == Item::PromptsMenu {
            return prompt_entries(&self.prompts);
        }
        match &self.target {
            Target::Tab(id) => {
                let Some(index) = kennel.index_of(*id) else {
                    return Vec::new();
                };
                match self.sub_of {
                    Item::SessionMenu => session_entries(kennel, index, self.earlier_fork),
                    Item::AccountMenu => account_entries(kennel, index),
                    Item::NotifyMenu(_) => notify_entries(kennel, index),
                    Item::ViewMenu => view_entries(kennel, index),
                    Item::DiskMenu => {
                        disk_entries(kennel, index, branches, self.there(kennel, index))
                    }
                    Item::MoveMenu => tab_moves(kennel, index),
                    _ => Vec::new(),
                }
            }
            Target::Tabs(ids) if self.sub_of == Item::MoveMenu => picked_moves(kennel, ids),
            Target::Folder(id) if self.sub_of == Item::MoveMenu => kennel
                .folder_index(id)
                .map(|index| folder_moves(kennel, index))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    // Skips separators and disabled items, wrapping at the ends. In an open
    // submenu it moves there.
    pub fn step(&mut self, step: isize, kennel: &Kennel, branches: &Branches) {
        self.stop_crossing();
        if self.sub_open {
            let entries = self.sub_entries(kennel, branches);
            self.sub_selected = next_usable(&entries, self.sub_selected, step);
        } else {
            let entries = self.entries(kennel);
            self.selected = next_usable(&entries, self.selected, step).or(self.selected);
        }
    }

    // A letter moves the highlight to the next line starting with it,
    // round to the first again, so "m" walks the moves. In an open submenu
    // it walks the folders. False when no line starts with it.
    pub fn jump(&mut self, letter: char, kennel: &Kennel, branches: &Branches) -> bool {
        let sub = self.sub_open;
        let (entries, at) = if sub {
            (self.sub_entries(kennel, branches), self.sub_selected)
        } else {
            (self.entries(kennel), self.selected)
        };
        let starts = |i: usize| match entries[i] {
            Some((item, true)) => self
                .label_of(item, kennel, sub)
                .chars()
                .next()
                .is_some_and(|c| c.to_lowercase().eq(letter.to_lowercase())),
            _ => false,
        };
        let n = entries.len();
        let from = at.map_or(0, |i| i + 1);
        let Some(next) = (0..n).map(|k| (from + k) % n).find(|&i| starts(i)) else {
            return false;
        };
        self.stop_crossing();
        if sub {
            self.sub_selected = Some(next);
        } else {
            self.selected = Some(next);
        }
        true
    }

    // A line's words: a saved prompt's own, else the item's.
    fn label_of(&self, item: Item, kennel: &Kennel, sub: bool) -> String {
        match item {
            Item::PromptAt(i) => self
                .prompts
                .get(i)
                .map_or(String::new(), |p| prompt_label(&p.text)),
            item => item.label(kennel, sub),
        }
    }

    // In the list from the key, a digit types the saved prompt at that
    // place. False for any other key, or a place with no prompt.
    pub fn digit(&mut self, key: &str) -> Option<(u64, usize)> {
        let Target::Prompts(tab) = self.target else {
            return None;
        };
        let n: usize = key.parse().ok().filter(|n| (1..=NUMBERED).contains(n))?;
        (n <= self.prompts.len()).then_some((tab, n - 1))
    }

    // Esc and left close an open submenu before the menu.
    pub fn close_sub(&mut self) -> bool {
        self.stop_crossing();
        let open = self.sub_open;
        self.sub_open = false;
        self.sub_selected = None;
        open
    }
}

// Whether `p` is inside the triangle abc (or on its edge): on the same side
// of all three edges.
fn in_triangle(p: Point<Pixels>, a: Point<Pixels>, b: Point<Pixels>, c: Point<Pixels>) -> bool {
    let side = |u: Point<Pixels>, v: Point<Pixels>| {
        f32::from(v.x - u.x) * f32::from(p.y - u.y) - f32::from(v.y - u.y) * f32::from(p.x - u.x)
    };
    let sides = [side(a, b), side(b, c), side(c, a)];
    !(sides.iter().any(|s| *s < 0.) && sides.iter().any(|s| *s > 0.))
}

fn next_usable(entries: &[Entry], at: Option<usize>, step: isize) -> Option<usize> {
    let usable: Vec<usize> = (0..entries.len())
        .filter(|&i| matches!(entries[i], Some((_, true))))
        .collect();
    if usable.is_empty() {
        return None;
    }
    let at = at.and_then(|s| usable.iter().position(|&i| i == s));
    let n = usable.len() as isize;
    let next = match at {
        Some(at) => (at as isize + step.signum()).rem_euclid(n),
        None if step > 0 => 0,
        None => n - 1,
    };
    Some(usable[next as usize])
}

// What a menu draws.
struct MenuLook {
    position: Point<Pixels>,
    anchor: Anchor,
    lines: Vec<Line>,
    // The submenu, beside the line that opened it.
    sub: Option<SubLook>,
    // The submenu opens to the left when there is no room on the right,
    // and is never wider than `sub_max` px, the room on the side it opens.
    flip: bool,
    sub_max: f32,
    // The lowest the submenu's bottom may reach, from the menu's top, and
    // how far above the menu's top its top may rise.
    sub_bottom: f32,
    sub_ceiling: f32,
}

// Which side the submenu opens on, and how wide it may be there. The menu
// hangs from `x` px into a window `width` px wide, by its right edge when
// `by_right`, and is pushed back inside the window to keep `clear` (left,
// right) px from its edges (keep_clear). It is drawn from MENU_WIDTH to
// MENU_MAX wide, so the room on each side is taken from the furthest that
// side's edge can end up, and a submenu there fits however wide the menu
// turns out. Never under SUB_MIN.
fn sub_side(x: f32, by_right: bool, width: f32, clear: (f32, f32)) -> (bool, f32) {
    let (clear_left, clear_right) = clear;
    let inner = width - clear_right;
    let edge = x.min(inner).max(clear_left);
    let (left, right) = if by_right {
        let left = (edge - MENU_MAX).max(clear_left);
        (left, edge.max((clear_left + MENU_MAX).min(inner)))
    } else {
        let left = edge.min(inner - MENU_MAX).max(clear_left);
        (left, (edge + MENU_MAX).min(inner))
    };
    let after = width - right - SUB_CLEAR;
    let before = left - SUB_CLEAR;
    if after >= SUB_MAX || after >= before {
        (false, after.clamp(SUB_MIN, SUB_MAX))
    } else {
        (true, before.clamp(SUB_MIN, SUB_MAX))
    }
}

// How tall a list of lines is, and the surface around it with the padding
// popover_surface draws (its edge is a shadow, which takes no room).
fn lines_height(lines: &[Line]) -> f32 {
    lines
        .iter()
        .map(|l| {
            if l.item.is_some() {
                H_MENU_LINE
            } else {
                SEPARATOR
            }
        })
        .sum()
}

fn surface_height(lines: &[Line]) -> f32 {
    lines_height(lines) + 2. * S4
}

// Where the menu's top ends up in a window `window` px tall: it hangs from
// `y` by its top, or by its bottom when `by_bottom`, and is pushed back
// inside to keep `clear` (top, bottom) px from the edges it runs past, as
// snap_to_window_with_margin does.
fn menu_top(y: f32, by_bottom: bool, height: f32, window: f32, clear: (f32, f32)) -> f32 {
    let (clear_top, clear_bottom) = clear;
    let mut top = if by_bottom { y - height } else { y };
    if top + height > window {
        top -= top + height - window + clear_bottom;
    }
    if top < 0. {
        top = clear_top;
    }
    top
}

// Where the submenu's top sits from the menu's top: level with its line,
// moved up when it would run past `bottom`, even above the menu's top, but
// never more than `ceiling` px above it, where the window's top margin is.
// One taller than all of that is drawn `bottom + ceiling` px tall and
// scrolls.
fn sub_top(level: f32, height: f32, bottom: f32, ceiling: f32) -> f32 {
    level.min(bottom - height).max(-ceiling)
}

#[derive(Clone)]
struct SubLook {
    // The line it opened from.
    at: usize,
    lines: Vec<Line>,
}

#[derive(Clone)]
struct Line {
    // None is a separator.
    item: Option<Item>,
    label: String,
    // The key that does the same, or "".
    keys: String,
    // Quieter words at its end, such as an earlier session's age and
    // turns, or "".
    detail: String,
    // Why it is greyed out, shown instead of the key, or "".
    why_off: &'static str,
    enabled: bool,
    selected: bool,
}

// The longest an earlier session's title is in its submenu, in characters.
const EARLIER_TITLE: usize = 40;

// Each earlier session's line says its title, and beside it when it ended
// and how many turns it had; picking it forks it when `fork` is on.
fn earlier_lines(lines: &mut [Line], list: &[Earlier], fork: bool, now: SystemTime) {
    for line in lines {
        let Some(Item::EarlierAt(i)) = line.item else {
            continue;
        };
        let Some(earlier) = list.get(i) else {
            continue;
        };
        let title = fit(&earlier.session.title, EARLIER_TITLE);
        line.label = if fork { format!("Fork {title}") } else { title };
        line.detail = earlier_detail(earlier, now);
    }
}

// "3h ago · 12 turns", "now · 1 turn", "2d ago · 900+ turns".
fn earlier_detail(earlier: &Earlier, now: SystemTime) -> String {
    let age = match attention::ago(now.duration_since(earlier.ended).unwrap_or_default()) {
        now if now == "now" => now,
        age => format!("{age} ago"),
    };
    let turns = match (earlier.turns, earlier.partial) {
        (1, false) => "1 turn".to_string(),
        (n, false) => format!("{n} turns"),
        (n, true) => format!("{n}+ turns"),
    };
    format!("{age} · {turns}")
}

// The longest a saved prompt is in a menu, in characters.
const PROMPT_CHARS: usize = 48;

// A saved prompt on one line, cut to fit a menu.
fn prompt_label(text: &str) -> String {
    fit(&one_line(text), PROMPT_CHARS)
}

// Each saved prompt's line says the prompt, and "sends" when enter goes
// after it; in the list from the key, the first nine have their digit.
fn prompt_lines(lines: &mut [Line], prompts: &[SavedPrompt], numbered: bool) {
    for line in lines {
        let Some(Item::PromptAt(i)) = line.item else {
            continue;
        };
        let Some(prompt) = prompts.get(i) else {
            continue;
        };
        line.label = prompt_label(&prompt.text);
        line.detail = if prompt.send { sends() } else { String::new() };
        if numbered && i < NUMBERED {
            line.keys = (i + 1).to_string();
        }
    }
}

// The keys act on the active tab, so a menu shows them only when that is
// the tab it is for.
fn lines(
    entries: &[Entry],
    selected: Option<usize>,
    sub: bool,
    keys: bool,
    kennel: &Kennel,
) -> Vec<Line> {
    entries
        .iter()
        .enumerate()
        .map(|(i, entry)| match entry {
            Some((item, enabled)) => Line {
                item: Some(*item),
                label: item.label(kennel, sub),
                keys: if keys { item.keys() } else { String::new() },
                detail: String::new(),
                why_off: if *enabled { "" } else { item.why_off() },
                enabled: *enabled,
                selected: selected == Some(i),
            },
            None => Line {
                item: None,
                label: String::new(),
                keys: String::new(),
                detail: String::new(),
                why_off: "",
                enabled: false,
                selected: false,
            },
        })
        .collect()
}

impl Workspace {
    pub(super) fn activate_menu(
        &mut self,
        mut menu: Menu,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let item = if menu.sub_open {
            let entries = menu.sub_entries(&self.kennel, &self.branches);
            menu.sub_selected
                .and_then(|i| entries.get(i).copied().flatten())
        } else {
            let entries = menu.entries(&self.kennel);
            menu.selected
                .and_then(|i| entries.get(i).copied().flatten())
        }
        .filter(|(_, enabled)| *enabled);
        // "move to" opens its folders, the brake its choices, and the menu
        // stays.
        if let Some((of, _)) = item.filter(|(item, _)| item.opens_sub()) {
            menu.stop_crossing();
            menu.open_sub(of, &self.kennel, &self.branches);
            self.overlay = Some(Overlay::Menu(menu));
            cx.notify();
            return;
        }
        // "Fork Instead" turns the earlier sessions' lines into forks, and
        // back, with the submenu still open.
        if let Some((Item::EarlierFork(fork), _)) = item {
            menu.earlier_fork = !fork;
            self.overlay = Some(Overlay::Menu(menu));
            cx.notify();
            return;
        }
        self.close_overlay(window, cx);
        if let Some((item, _)) = item {
            match menu.target {
                Target::Tab(id) if matches!(item, Item::EarlierAt(_)) => {
                    self.pick_earlier(id, item, menu.earlier_fork, window, cx);
                }
                Target::Tab(id) | Target::Prompts(id) if matches!(item, Item::PromptAt(_)) => {
                    if let Item::PromptAt(at) = item {
                        self.send_saved_prompt(id, at, window, cx);
                    }
                }
                Target::Tab(_) | Target::Prompts(_) if item == Item::PromptsManage => {
                    self.manage_prompts(window, cx);
                }
                Target::Prompts(_) => {}
                Target::Tab(id) => self.run_item(id, item, window, cx),
                Target::Tabs(ids) => self.run_picked_item(ids, item, window, cx),
                Target::Folder(id) => self.run_folder_item(id, item, window, cx),
                Target::File(tab, place) => self.run_file_item(tab, place, item, window, cx),
                Target::New => match item {
                    Item::NewTab => self.open_new_tab(window, cx),
                    Item::NewFolder => self.make_folder(&[], window, cx),
                    _ => {}
                },
            }
        }
    }

    // A tab's menu reads its earlier sessions as it opens, off the UI
    // thread, unless they are read already for the session it runs now.
    // The submenu says "Reading…" until they land.
    pub(super) fn read_earlier(&self, menu: &mut Menu, cx: &mut Context<Workspace>) {
        let Target::Tab(id) = menu.target else {
            return;
        };
        let Some(lookup) = self
            .kennel
            .index_of(id)
            .and_then(|index| self.kennel.earlier_lookup(index))
        else {
            return;
        };
        menu._earlier = cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { lookup.run() }).await;
            let _ = this.update(cx, |this, cx| {
                if !this.kennel.learn_earlier(found) {
                    return;
                }
                // Opened while "Reading…" had nothing to highlight: the
                // keys find the first session now.
                if let Some(Overlay::Menu(menu)) = &mut this.overlay
                    && menu.sub_open
                    && menu.sub_of == Item::SessionMenu
                    && menu.sub_selected.is_none()
                {
                    menu.open_sub(Item::SessionMenu, &this.kennel, &this.branches);
                }
                cx.notify();
            });
        });
    }

    // The demo step `earlier`: the active tab's menu with "Session" open,
    // for screenshots.
    #[cfg(debug_assertions)]
    pub(super) fn demo_earlier(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let mut menu = Menu::new(id, point(px(180.), px(120.)));
        if self
            .kennel
            .index_of(id)
            .is_some_and(|i| self.kennel.has_earlier(i))
        {
            menu.open_sub(Item::SessionMenu, &self.kennel, &self.branches);
        }
        self.open_overlay(Overlay::Menu(menu), window, cx);
    }

    // The demo step `brake-menu`: the active tab's more menu with its
    // brake line lit and its choices open, for screenshots. The pane header
    // must have been drawn, for the button it hangs from.
    #[cfg(debug_assertions)]
    pub(super) fn demo_brake_menu(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let index = self.kennel.index_of(id);
        let (Some(index), Some(tab), Some(button)) =
            (index, self.kennel.by_id(id), self.more_button.get())
        else {
            return;
        };
        let mut menu = Menu::under(id, button);
        menu.undo = self.prefs.undo;
        menu.brake_windows = self.brake_windows(tab);
        let item = Item::BrakeMenu(tab.spec.brake);
        menu.selected = tab_entries(&self.kennel, index, menu.undo)
            .iter()
            .position(|e| e.is_some_and(|(i, _)| i == item));
        menu.open_sub(item, &self.kennel, &self.branches);
        self.open_overlay(Overlay::Menu(menu), window, cx);
    }

    // The demo step `prompts-menu`: the active tab's menu with its saved
    // prompts open, for screenshots.
    #[cfg(debug_assertions)]
    pub(super) fn demo_prompts_menu(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let mut menu = Menu::new(id, point(px(180.), px(120.)));
        menu.prompts = self.prefs.prompts.clone();
        menu.open_sub(Item::PromptsMenu, &self.kennel, &self.branches);
        self.open_overlay(Overlay::Menu(menu), window, cx);
    }

    // An earlier session picked in a tab's menu: resumed in a new tab, or
    // forked through the fork path (ask_fork). One whose folder is gone is
    // refused, as the picker would. A new tab starts only after the look
    // through the processes (Workspace::open_earlier).
    fn pick_earlier(
        &mut self,
        id: u64,
        item: Item,
        fork: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Item::EarlierAt(at) = item else {
            return;
        };
        let Some(session) = self
            .kennel
            .index_of(id)
            .and_then(|index| self.kennel.earlier(index)?.get(at))
            .map(|earlier| earlier.session.clone())
        else {
            return;
        };
        if fork {
            self.ask_fork(session, window, cx);
            return;
        }
        if !session.cwd.is_dir() {
            let folder = kennel::paths::tilde(&session.cwd, &self.kennel.home);
            self.toast(format!("{folder} isn't there any more"), true, cx);
            return;
        }
        // Written since the list was read, so the list is out of date too:
        // the menu reads it again next time. Whether to ask is the look's.
        let written = std::fs::metadata(&session.path).and_then(|m| m.modified());
        if written.map_or(true, |at| at != session.modified) {
            self.kennel.forget_earlier(id);
        }
        self.open_earlier(&session, window, cx);
    }

    fn run_file_item(
        &mut self,
        tab: u64,
        place: Place,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match item {
            Item::OpenFile => self.open_target(tab, ClickTarget::File(place), window, cx),
            Item::RevealFile => self.reveal_file(&place.path, cx),
            Item::WhoWrote => {
                let line = place.line.map(|l| l as usize);
                self.show_who(place.path, line, window, cx);
            }
            Item::CopyFilePath => {
                let text = match place.line {
                    Some(line) => format!("{}:{line}", place.path.display()),
                    None => place.path.display().to_string(),
                };
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.done("Copied path".into(), cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn run_item(&mut self, id: u64, item: Item, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(index) = self.kennel.index_of(id) else {
            return;
        };
        let cwd = self.kennel.tabs[index].spec.cwd.clone();
        match item {
            Item::Rename => self.start_rename(Renaming::Tab(id), window, cx),
            Item::Sleep => self.sleep(id, window, cx),
            Item::Wake => self.wake(id, window, cx),
            Item::NewSession => self.start(index, true, window, cx),
            Item::MoveUp | Item::MoveDown => {
                let step = if item == Item::MoveUp { -1 } else { 1 };
                self.step_tab_asking(id, step, window, cx);
            }
            Item::MoveTo(folder) => {
                let folder = self.kennel.folders.get(folder).map(|f| f.id.clone());
                if let Some(folder) = folder {
                    self.place_tabs(vec![id], Group::In(folder), None, window, cx);
                }
            }
            Item::MoveToNew => self.make_folder(&[id], window, cx),
            Item::TakeOut => self.place_tabs(vec![id], Group::Loose(None), None, window, cx),
            Item::SpaceTo(space) => self.move_tabs_to_space(&[id], space, window, cx),
            Item::SpaceNew => self.ask_new_workspace(vec![id], None, window, cx),
            Item::Timeline => self.open_timeline(id, window, cx),
            Item::HandOff => self.hand_off_tab(id, window, cx),
            Item::CopyAnswer => self.copy_tab_answer(id, cx),
            Item::OpenInEditor => self.open_folder_in_editor(id, window, cx),
            Item::OpenFolder => cx.open_with_system(&cwd),
            Item::CopyPath => {
                cx.write_to_clipboard(ClipboardItem::new_string(cwd.display().to_string()));
                self.done("Copied path".into(), cx);
            }
            Item::CopyResume => {
                let command = self.resume_command(index);
                cx.write_to_clipboard(ClipboardItem::new_string(command));
                self.done("Copied resume command".into(), cx);
            }
            Item::NewWorktreeTab => self.open_worktree_tab(id, window, cx),
            Item::RemoveWorktree => {
                let worktree = self.kennel.by_id(id).and_then(|tab| {
                    let worktree = self.branches.of(tab)?.worktree.as_ref()?;
                    Some((worktree.top.clone(), worktree.main.clone()))
                });
                if let Some((top, main)) = worktree {
                    self.confirm(Confirm::RemoveWorktree { top, main }, window, cx);
                }
            }
            Item::Close => self.ask_close(id, window, cx),
            Item::AddNote | Item::EditNote => self.start_note(id, window, cx),
            Item::Pin if self.kennel.pin(id, None) => self.save(cx),
            Item::Unpin if self.kennel.unpin(id) => self.save(cx),
            Item::BrakeAt(brake) => self.set_brake(id, Some(brake), cx),
            Item::BrakeOff => self.set_brake(id, None, cx),
            Item::SnoozeFor(i) => {
                let until = attention::SNOOZES
                    .get(i)
                    .map(|d| Until::At(SystemTime::now() + *d));
                if until.is_some() {
                    self.set_snooze(id, until, cx);
                }
            }
            Item::SnoozeOpened => self.set_snooze(id, Some(Until::Opened), cx),
            Item::SnoozeOff => self.set_snooze(id, None, cx),
            Item::Watch(_) => self.open_watch(id, window, cx),
            Item::Unwatch => self.stop_watch(id, cx),
            Item::ResetTerminal => {
                if let Some(run) = self.kennel.by_id(id).and_then(|t| t.run()) {
                    run.view.update(cx, |view, cx| view.reset_terminal(cx));
                }
            }
            Item::SplitHere(down) => {
                self.show(index, window, cx);
                let side = if down { Side::Down } else { Side::Right };
                self.start_split(Some(side), window, cx);
            }
            Item::ShowBeside(down) => {
                let side = if down { Side::Down } else { Side::Right };
                self.split_with(side, index, window, cx);
            }
            Item::SwapWith(place) => self.swap_pane_of(id, place, cx),
            Item::Zoom(_) => {
                self.show(index, window, cx);
                self.toggle_zoom(cx);
            }
            Item::ClosePane => self.close_pane_of(id, window, cx),
            Item::ContinueOn(_, i) | Item::RunOn(_, i) | Item::NewTabOn(_, i) => {
                let other = (self.kennel.by_id(id))
                    .and_then(|t| self.kennel.others_for(t).into_iter().nth(i));
                if let Some(other) = other {
                    match item {
                        Item::ContinueOn(..) => self.continue_on(id, other, window, cx),
                        Item::RunOn(..) => self.run_on(id, other.dir, cx),
                        _ => self.new_tab_on(id, other, window, cx),
                    }
                }
            }
            Item::ResumeOn(_) => self.resume_on_own(id, window, cx),
            Item::AccountPlace(_) => self.account_of_place(id, window, cx),
            Item::FollowPlace(_) => self.follow_place(id, window, cx),
            _ => {}
        }
        cx.notify();
    }

    // The account submenu's figures: the tab's account's use beside its
    // line, and each other account's beside going on there.
    fn account_lines(&self, id: u64, lines: &mut [Line]) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let provider = tab.spec.provider;
        let others = self.kennel.others_for(tab);
        let here = self.kennel.tab_dir(tab);
        for line in lines {
            let dir = match line.item {
                Some(Item::AccountOn(_)) => here.clone(),
                Some(Item::ContinueOn(_, i) | Item::RunOn(_, i)) => {
                    others.get(i).map(|o| o.dir.clone())
                }
                Some(Item::ResumeOn(_)) => self.kennel.resume_account(id).map(|o| o.dir),
                _ => None,
            };
            let room = dir.and_then(|d| self.account_room(provider, &d));
            line.detail = match (line.item, room) {
                (Some(Item::AccountOn(_)), Some((five, week))) => {
                    format!("5h {}% · week {}%", five.round(), week.round())
                }
                (_, Some(room)) => super::account_setting::used_words(room),
                _ => String::new(),
            };
        }
    }

    // The selection stays picked after a move, so it can go on somewhere
    // else; the tabs keep their order.
    fn run_picked_item(
        &mut self,
        ids: Vec<u64>,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match item {
            Item::SleepTabs(_) => self.sleep_all(&ids, window, cx),
            Item::WakeTabs(_) => self.wake_all(&ids, window, cx),
            Item::CloseTabs(_) => self.ask_close_all(ids, window, cx),
            Item::MoveTo(folder) => {
                let folder = self.kennel.folders.get(folder).map(|f| f.id.clone());
                if let Some(folder) = folder {
                    self.place_tabs(ids, Group::In(folder), None, window, cx);
                }
            }
            Item::MoveToNew => self.make_folder(&ids, window, cx),
            // Pinned tabs stay pinned: taking out is for the folder's rows.
            Item::TakeOut => {
                let held: Vec<u64> = ids
                    .iter()
                    .filter_map(|&id| self.kennel.by_id(id))
                    .filter(|t| t.spec.folder.is_some() && !t.spec.pinned)
                    .map(|t| t.id)
                    .collect();
                self.place_tabs(held, Group::Loose(None), None, window, cx);
            }
            Item::SpaceTo(space) => self.move_tabs_to_space(&ids, space, window, cx),
            Item::SpaceNew => self.ask_new_workspace(ids, None, window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn run_folder_item(
        &mut self,
        id: String,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(index) = self.kennel.folder_index(&id) else {
            return;
        };
        match item {
            Item::Rename => self.start_rename(Renaming::Folder(id), window, cx),
            Item::CompareRace => self.open_race(id, window, cx),
            Item::TidyRace => {
                self.open_race(id, window, cx);
                self.open_tidy(None, cx);
            }
            Item::NewTabHere => self.open_new_tab_in(id, window, cx),
            Item::Account => self.open_accounts(EnvFor::Folder(id), window, cx),
            Item::Environment => self.open_env(id, window, cx),
            Item::SaveSet => self.open_save_set(id, window, cx),
            Item::DeleteSet => {
                let name = self.kennel.folders[index].name.clone();
                if let Some(set) = sets::find(&self.kennel.sets, &name) {
                    let name = set.name.clone();
                    self.ask_delete_set(name, window, cx);
                }
            }
            Item::Fold | Item::Unfold => {
                self.kennel.toggle_folder(&id);
                self.save(cx);
            }
            Item::FolderUp | Item::FolderDown => {
                let at = self.kennel.folder_step(&id, item == Item::FolderDown);
                if let Some(at) = at
                    && self.place_folder_asking(id.clone(), at, window, cx)
                {
                    self.save(cx);
                }
            }
            Item::TakeOut => {
                if let Some(at) = self.kennel.folder_out(&id)
                    && self.place_folder_asking(id.clone(), at, window, cx)
                {
                    self.save(cx);
                }
            }
            Item::SpaceTo(space) => {
                let to = self.kennel.spaces.get(space).map(|s| s.id.clone());
                if let Some(to) = to {
                    self.move_folder_to_space(&id, &to, window, cx);
                }
            }
            Item::SpaceNew => self.ask_new_workspace(Vec::new(), Some(id), window, cx),
            // Deleting a folder closes nothing, so it asks only when a tab
            // in it would look for its session under another account.
            Item::DeleteFolder => self.ask_delete_folder(id, window, cx),
            _ => {}
        }
        cx.notify();
    }

    // What was in the folder stays where it was.
    pub(super) fn delete_folder_now(&mut self, id: &str, cx: &mut Context<Workspace>) {
        let Some(index) = self.kennel.folder_index(id) else {
            return;
        };
        let name = self.kennel.folders[index].name.clone();
        let before = self.kennel.placing();
        let (held, pinned, inner) = self.kennel.delete_folder(id);
        let undo = Act::Undelete(Box::new((before, self.kennel.placing())));
        self.save(cx);
        let tabs = match (held, inner) {
            (0, 0) => String::new(),
            (1, 0) => ", its tab stays".into(),
            (n, 0) => format!(", its {n} tabs stay"),
            (0, 1) => ", the folder in it stays".into(),
            (0, f) => format!(", the {f} folders in it stay"),
            (n, f) => {
                let tabs = if n == 1 { "tab" } else { "tabs" };
                let folders = if f == 1 { "folder" } else { "folders" };
                format!(", its {n} {tabs} and {f} {folders} stay")
            }
        };
        // Pinned tabs drawn above it were in it too, and lose its settings
        // without a sign.
        let pins = match pinned {
            0 => String::new(),
            1 => ", 1 pinned tab leaves it".into(),
            n => format!(", {n} pinned tabs leave it"),
        };
        let text = format!("Deleted {}{tabs}{pins}", fit(&name, 24));
        self.notice(Note::Done, text, Some(undo), cx);
        cx.notify();
    }

    // The toast's Undo: the folder back with its name, environment and
    // what it held, unless the sidebar changed since.
    pub(super) fn undelete_folder(
        &mut self,
        before: &Placing,
        after: &Placing,
        cx: &mut Context<Workspace>,
    ) {
        if !self.kennel.undelete_folder(before, after) {
            let text = "The sidebar changed since, so the folder can't come back";
            self.toast(text.into(), false, cx);
            return;
        }
        self.save(cx);
        cx.notify();
    }

    // What you would type in another terminal to get this session back,
    // with the folder's variables, or the session's account, in front
    // (Kennel::resume_elsewhere).
    fn resume_command(&self, index: usize) -> String {
        let spec = &self.kennel.tabs[index].spec;
        let Some((vars, launch)) = self.kennel.resume_elsewhere(index) else {
            return String::new();
        };
        let mut words = resume_vars(&vars);
        words.push(quote(&launch.program));
        words.extend(launch.args.iter().map(|w| quote(w)));
        let command = words;
        format!(
            "cd {} && {}",
            quote(&spec.cwd.to_string_lossy()),
            command.join(" ")
        )
    }

    // Opens where it was asked for, all there in its first frame, and is
    // gone in the frame it closes; its submenu the same, as a desktop's own
    // menus do.
    pub(super) fn render_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Menu(menu)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let entries = menu.entries(&self.kennel);
        // A selection's menu is what the keys act on too.
        let keys = match &menu.target {
            Target::Tab(id) => {
                self.kennel.tab().map(|t| t.id) == Some(*id) && self.key_targets() == [*id]
            }
            // New tab and New folder are the window's own keys.
            Target::Tabs(_) | Target::New => true,
            Target::Folder(_) | Target::File(..) | Target::Prompts(_) => false,
        };
        let mut main = lines(&entries, menu.selected, false, keys, &self.kennel);
        let numbered = matches!(menu.target, Target::Prompts(_));
        prompt_lines(&mut main, &menu.prompts, numbered);
        let sub = menu
            .sub_open
            .then(|| {
                let at = entries
                    .iter()
                    .position(|e| e.is_some_and(|(item, _)| item == menu.sub_of))?;
                let sub = menu.sub_entries(&self.kennel, &self.branches);
                let mut sub_lines = lines(&sub, menu.sub_selected, true, keys, &self.kennel);
                if let (Item::SessionMenu, Target::Tab(id)) = (menu.sub_of, &menu.target)
                    && let Some(list) = self
                        .kennel
                        .index_of(*id)
                        .and_then(|index| self.kennel.earlier(index))
                {
                    earlier_lines(&mut sub_lines, list, menu.earlier_fork, SystemTime::now());
                }
                if let (Item::AccountMenu, Target::Tab(id)) = (menu.sub_of, &menu.target) {
                    self.account_lines(*id, &mut sub_lines);
                }
                prompt_lines(&mut sub_lines, &menu.prompts, false);
                Some((at, sub_lines))
            })
            .flatten();
        let sub_bounds = menu.sub_bounds.clone();
        let viewport = window.viewport_size();
        let clear = keep_clear(window);
        let (flip, sub_max) = sub_side(
            f32::from(menu.position.x),
            matches!(menu.anchor, Anchor::TopRight | Anchor::BottomRight),
            f32::from(viewport.width),
            (f32::from(clear.left), f32::from(clear.right)),
        );
        let window_height = f32::from(viewport.height);
        let top = menu_top(
            f32::from(menu.position.y),
            matches!(menu.anchor, Anchor::BottomLeft | Anchor::BottomRight),
            surface_height(&main),
            window_height,
            (f32::from(clear.top), f32::from(clear.bottom)),
        );
        let sub_bottom = window_height - f32::from(clear.bottom) - top;
        let sub_ceiling = (top - f32::from(clear.top)).max(0.);
        let (position, anchor) = (menu.position, menu.anchor);
        let sub = sub.map(|(at, lines)| SubLook { at, lines });
        let look = MenuLook {
            position,
            anchor,
            lines: main,
            sub,
            flip,
            sub_max,
            sub_bottom,
            sub_ceiling,
        };
        // It comes down into place when it hangs from its anchor, up when it
        // stands on it.
        let from = match anchor {
            Anchor::BottomLeft | Anchor::BottomRight => 1.,
            _ => -1.,
        };
        let menu = self
            .popped_in(draw_menu(&look, &t, cx, sub_bounds), from)
            .id("menu")
            .role(Role::Menu)
            .aria_label("Menu")
            .key_context(format!("{OVERLAY} {MENU}").as_str())
            .track_focus(&self.overlay_focus)
            .tab_group()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // Typing a line's first letter goes to it; enter then acts. In
            // the saved prompts' list a digit types the prompt at once.
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if !e.keystroke.modifiers.modified()
                    && let Some(Overlay::Menu(menu)) = &mut this.overlay
                    && let Some((tab, at)) = menu.digit(&e.keystroke.key)
                {
                    cx.stop_propagation();
                    this.close_overlay(window, cx);
                    this.send_saved_prompt(tab, at, window, cx);
                    return;
                }
                let mut chars = e.keystroke.key.chars();
                let (Some(letter), None) = (chars.next(), chars.next()) else {
                    return;
                };
                if e.keystroke.modifiers.modified() || !letter.is_alphabetic() {
                    return;
                }
                if let Some(Overlay::Menu(menu)) = &mut this.overlay
                    && menu.jump(letter, &this.kennel, &this.branches)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        div()
            .id("menu-catcher")
            .absolute()
            .inset_0()
            // A click outside only closes it, as for the usage popover: the
            // button that opened it would otherwise open it again.
            .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                this.close_overlay(window, cx);
                cx.stop_propagation();
            }))
            // The opening press let go anywhere but on a line that acts:
            // from now on only a click does.
            .on_mouse_up(MouseButton::Left, cx.listener(Self::opening_press_over))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::opening_press_over))
            .child(deferred(
                anchored()
                    .anchor(look.anchor)
                    .position(look.position)
                    .snap_to_window_with_margin(keep_clear(window))
                    .child(menu),
            ))
            .into_any_element()
    }
}

// How far a menu keeps from the window's edges: 8 px inside what the
// window shows, past the shadow's margin where kennel draws its own frame.
fn keep_clear(window: &Window) -> Edges<Pixels> {
    clear_of(crate::platform::window::margins(window))
}

fn clear_of(margin: Edges<Pixels>) -> Edges<Pixels> {
    let gap = px(S8);
    Edges {
        top: margin.top + gap,
        right: margin.right + gap,
        bottom: margin.bottom + gap,
        left: margin.left + gap,
    }
}

// The menu's surface with its submenu beside it: its lines take the pointer
// and it notes where the submenu was drawn.
fn draw_menu(
    look: &MenuLook,
    t: &Tokens,
    cx: &mut Context<Workspace>,
    sub_bounds: SubBounds,
) -> Div {
    let opened = look.sub.as_ref().map(|sub| sub.at);
    let read_as_focused = focused_line(look);
    let chevrons = has_chevrons(&look.lines);
    let main: Vec<AnyElement> = look
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let focused = read_as_focused == Some((false, i));
            draw_line(i, line, Lines::main(chevrons), opened, focused, t, cx)
        })
        .collect();
    let sub = look.sub.as_ref().map(|sub| {
        // Lined up so its first folder sits level with "move to", unless
        // that would run it off the window's bottom.
        let height = surface_height(&sub.lines);
        let top = sub_top(
            lines_height(&look.lines[..sub.at]),
            height,
            look.sub_bottom,
            look.sub_ceiling,
        );
        let chevrons = has_chevrons(&sub.lines);
        let rows: Vec<AnyElement> = sub
            .lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let focused = read_as_focused == Some((true, i));
                draw_line(i, line, Lines::sub(chevrons), None, focused, t, cx)
            })
            .collect();
        // A menu of its own, named by the line that opens it.
        let name = look.lines.get(sub.at).map(|line| line.label.clone());
        let surface = popover_surface(t)
            .id("submenu")
            .role(Role::Menu)
            .when_some(name, |el, name| el.aria_label(name))
            .min_w(px(SUB_WIDTH.min(look.sub_max)))
            .max_w(px(look.sub_max))
            .max_h(px(look.sub_bottom + look.sub_ceiling))
            .overflow_y_scroll()
            .children(rows);
        let overlap = px(-S4);
        let place = div().absolute().top(px(top));
        if look.flip {
            place.right(relative(1.)).mr(overlap).child(surface)
        } else {
            place.left(relative(1.)).ml(overlap).child(surface)
        }
    });
    div()
        .relative()
        .child(
            popover_surface(t)
                .min_w(px(MENU_WIDTH))
                .max_w(px(MENU_MAX))
                .children(main),
        )
        .children(sub)
        .occlude()
        .on_children_prepainted(move |children, _, _| sub_bounds.set(children.get(1).copied()))
}

// A menu with a line that opens a submenu keeps a chevron's column at the
// end of every line, so the keys end on one edge whether or not a chevron
// follows them.
fn has_chevrons(lines: &[Line]) -> bool {
    lines
        .iter()
        .any(|line| line.item.is_some_and(Item::opens_sub))
}

// The one line a screen reader reads as focused, as (in the submenu,
// index): the submenu's highlighted line while it has one, else the menu's.
// The line that opened the submenu stays highlighted beside it, but only one
// element in a frame may be the focused menu's active descendant.
fn focused_line(look: &MenuLook) -> Option<(bool, usize)> {
    let lit = |lines: &[Line]| lines.iter().position(|line| line.selected);
    match look.sub.as_ref().and_then(|sub| lit(&sub.lines)) {
        Some(i) => Some((true, i)),
        None => lit(&look.lines).map(|i| (false, i)),
    }
}

// Which of the two menus a line is drawn in, and whether that menu keeps a
// chevron's column on every line (has_chevrons).
#[derive(Clone, Copy)]
struct Lines {
    sub: bool,
    chevrons: bool,
}

impl Lines {
    fn main(chevrons: bool) -> Lines {
        Lines {
            sub: false,
            chevrons,
        }
    }

    fn sub(chevrons: bool) -> Lines {
        Lines {
            sub: true,
            chevrons,
        }
    }
}

fn draw_line(
    index: usize,
    line: &Line,
    lines: Lines,
    // The line whose submenu is open.
    opened: Option<usize>,
    // Read as the focused line (focused_line).
    focused: bool,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let Lines { sub, chevrons } = lines;
    let Some(item) = line.item else {
        // Inset S8 from the menu's sides, past its S4 of padding, so it
        // reads as a pause between groups rather than a cut through them.
        return div()
            .my(px(S4))
            .mx(px(S8 - S4))
            .h(hairline())
            .bg(t.divider)
            .into_any_element();
    };
    // The highlighted line; "move to" or the brake stays lit while its
    // submenu is open. Lit, it takes the neutral selected fill every list
    // has, its words and marks in their own colors: the accent is kept for
    // a tab waiting on you, the main button and the focus ring.
    let lit = (line.selected || opened == Some(index)) && line.enabled;
    let (text, mark, quiet) = match (line.enabled, item.danger()) {
        (false, _) if item.says_where() => (t.text_secondary, t.text_secondary, t.text_muted),
        // A line that can't be used is the line itself at half strength
        // (`dim` below), never a grey of its own.
        (false, _) => (t.text_primary, t.text_muted, t.text_muted),
        (true, true) => (t.danger_text, t.danger_text, t.text_muted),
        (true, false) => (t.text_primary, t.text_secondary, t.text_muted),
    };
    // Everything on a line that can't be used fades but the note saying
    // why, which stays muted at full strength so it is the line's one
    // readable reason, not its faintest word.
    let dim = !line.enabled && !item.says_where();
    let keys = line.keys.as_str();
    let id = if sub { "sub-item" } else { "menu-item" };
    // Read as a line of its menu; the lit one as focused while the keys
    // stay on the menu, as a list's selected row is.
    let el = div()
        .id((id, index))
        .role(Role::MenuItem)
        .when(focused, |el| el.aria_active_descendant())
        .when(item.opens_sub(), |el| {
            el.aria_expanded(opened == Some(index))
        })
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S10))
        .h(px(H_MENU_LINE))
        .px(px(S10))
        .rounded(px(R_XS))
        .typ(Type::Body)
        .text_color(text)
        .when(lit, |el| el.bg(t.selected))
        .child(icon(item.icon(), ICON, mark).when(dim, |el| el.opacity(DISABLED)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .pr(px(S8))
                .when(dim, |el| el.opacity(DISABLED))
                .child(line.label.clone()),
        )
        .when(!line.detail.is_empty(), |el| {
            el.child(
                div()
                    .flex_none()
                    .typ(Type::Small)
                    .text_color(quiet)
                    .when(dim, |el| el.opacity(DISABLED))
                    .child(line.detail.clone()),
            )
        })
        .when(!line.why_off.is_empty(), |el| {
            el.child(
                div()
                    .flex_none()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(line.why_off),
            )
        })
        .when(!keys.is_empty() && line.why_off.is_empty(), |el| {
            el.child(key_text(keys, quiet).when(dim, |el| el.opacity(DISABLED)))
        })
        .when(chevrons, |el| {
            el.child(div().flex().flex_none().justify_end().w(px(ICON)).when(
                item.opens_sub(),
                |el| {
                    el.child(
                        icon("icons/chevron-right.svg", ICON_SM, quiet)
                            .when(dim, |el| el.opacity(DISABLED)),
                    )
                },
            ))
        });
    if !line.enabled {
        return el.into_any_element();
    }
    el.on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
        let Some(Overlay::Menu(menu)) = &mut this.overlay else {
            return;
        };
        let before = (menu.selected, menu.sub_open, menu.sub_selected);
        if !sub && item.opens_sub() {
            menu.aim_from = Some(e.position);
        } else if !sub && menu.sub_open && menu.heading_for_sub(e.position) {
            // Crossing this line on the way to the submenu: it stays
            // open unless the pointer rests here.
            if menu.crossing != Some(index) {
                menu.crossing = Some(index);
                menu._rest = rest_on(index, cx);
            }
            return;
        }
        menu.stop_crossing();
        if sub {
            menu.sub_selected = Some(index);
        } else {
            // Pointing at "move to" opens its folders, and at the
            // brake its choices; any other line closes them.
            menu.selected = Some(index);
            if item.opens_sub() && menu.sub_of != item {
                menu.sub_of = item;
                menu.sub_selected = None;
            }
            menu.sub_open = item.opens_sub();
            if !menu.sub_open {
                menu.sub_selected = None;
            }
        }
        if before != (menu.selected, menu.sub_open, menu.sub_selected) {
            cx.notify();
        }
    }))
    .on_click(cx.listener(move |this, _, window, cx| {
        this.menu_line_chosen(sub, index, window, cx);
    }))
    // Pressed on the row that opened the menu and let go here: GPUI
    // calls that no click, since the press was elsewhere. A line that
    // opens a submenu only opens it, as natively.
    .when(!item.opens_sub(), |el| {
        el.on_mouse_up(MouseButton::Left, cx.listener(released(sub, index)))
            .on_mouse_up(MouseButton::Right, cx.listener(released(sub, index)))
    })
    .into_any_element()
}

// A button let go over line `index`: it acts when that button's press
// opened the menu and the pointer was dragged here.
fn released(
    sub: bool,
    index: usize,
) -> impl Fn(&mut Workspace, &MouseUpEvent, &mut Window, &mut Context<Workspace>) + 'static {
    move |this, e, window, cx| {
        let Some(Overlay::Menu(menu)) = &mut this.overlay else {
            return;
        };
        let Some((button, from)) = menu.opened_by.take() else {
            return;
        };
        if button == e.button && dragged(from, e.position) {
            cx.stop_propagation();
            this.menu_line_chosen(sub, index, window, cx);
        }
    }
}

impl Workspace {
    fn opening_press_over(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            menu.opened_by = None;
        }
    }

    fn menu_line_chosen(
        &mut self,
        sub: bool,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(Overlay::Menu(mut menu)) = self.overlay.take() {
            if sub {
                menu.sub_selected = Some(index);
            } else {
                menu.selected = Some(index);
                menu.sub_open = false;
            }
            self.activate_menu(menu, window, cx);
        }
    }
}

// The pointer stopped on line `index` while crossing it toward the submenu:
// after AIM_GRACE, if it is still there, the line takes the highlight and
// the submenu closes. One shot; leaving the line or reaching the submenu
// drops it.
fn rest_on(index: usize, cx: &mut Context<Workspace>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(AIM_GRACE).await;
        let _ = this.update(cx, |this, cx| {
            if let Some(Overlay::Menu(menu)) = &mut this.overlay
                && menu.crossing == Some(index)
            {
                menu.crossing = None;
                menu.selected = Some(index);
                menu.sub_open = false;
                menu.sub_selected = None;
                cx.notify();
            }
        });
    })
}

// The words resume_command puts before the program: each variable as
// `KEY=value`, the last one set winning as in the tab, and an account
// variable that means unset (launch::unset_when_empty) taken out with
// `env -u`, since `KEY=` there would reach claude as an empty folder name.
fn resume_vars(vars: &[(String, String)]) -> Vec<String> {
    let mut unset = Vec::new();
    let mut set = Vec::new();
    for (i, (key, value)) in vars.iter().enumerate() {
        if vars[i + 1..].iter().any(|(later, _)| later == key) {
            continue;
        }
        match launch::unset_when_empty(key, value) {
            true => unset.extend(["-u".to_string(), quote(key)]),
            false => set.push(format!("{key}={}", quote(value))),
        }
    }
    if unset.is_empty() {
        return set;
    }
    std::iter::once("env".to_string())
        .chain(unset)
        .chain(set)
        .collect()
}

fn quote(word: &str) -> String {
    let plain = word
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-=:@+".contains(c));
    if plain && !word.is_empty() {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Edges, point, px};

    use super::{
        Branches, Entry, Item, Kennel, MENU_MAX, MENU_WIDTH, Menu, SUB_CLEAR, SUB_MAX, SUB_MIN,
        account_entries, clear_of, dragged, in_triangle, lines, menu_top, next_usable, quote,
        resume_vars, sub_side, sub_top, tab_entries,
    };
    use super::{Line, MenuLook, SubLook, focused_line};
    use kennel::provider::Provider;
    use kennel::state::{Brake, BrakeWindow, TabSpec};

    fn kennel() -> Kennel {
        let missing = "/nonexistent/kennel-state".into();
        Kennel::load(missing, "/home/me".into(), "/".into()).0
    }

    // The brake's choices as their lines read, a separator as "-", and
    // whether each can be picked.
    fn brake_lines(now: Option<Brake>, windows: Option<&[BrakeWindow]>) -> Vec<(String, bool)> {
        let kennel = kennel();
        super::brake_entries(now, windows)
            .into_iter()
            .map(|e| match e {
                Some((item, on)) => (item.label(&kennel, true), on),
                None => ("-".into(), false),
            })
            .collect()
    }

    fn stops(window: &str) -> Vec<(String, bool)> {
        [10, 20, 30, 50, 75]
            .iter()
            .map(|at| (format!("Stop at {at}% of My {window} Window"), true))
            .collect()
    }

    // An account that reports only a week gets brakes on the week, and no
    // 5-hour brake that could never stop the tab.
    #[test]
    fn a_weekly_only_account_is_offered_only_weekly_brakes() {
        let weekly = [BrakeWindow::Weekly];
        assert_eq!(brake_lines(None, Some(&weekly)), stops("Weekly"));
    }

    // Both windows: the 5-hour choices, a pause, then the weekly ones; the
    // brake the tab has is left out, and "No Brake" ends the list.
    #[test]
    fn an_account_with_both_windows_is_offered_both() {
        let both = [BrakeWindow::FiveHour, BrakeWindow::Weekly];
        let mut want = stops("5-Hour");
        want.push(("-".into(), false));
        want.extend(stops("Weekly"));
        assert_eq!(brake_lines(None, Some(&both)), want);
        let now = Brake {
            at: 30,
            window: BrakeWindow::Weekly,
        };
        let lines = brake_lines(Some(now), Some(&both));
        assert!(
            !lines
                .iter()
                .any(|(l, _)| l == "Stop at 30% of My Weekly Window")
        );
        assert!(
            lines
                .iter()
                .any(|(l, _)| l == "Stop at 30% of My 5-Hour Window")
        );
        assert_eq!(lines.last(), Some(&("No Brake".into(), true)));
        assert_eq!(
            Item::BrakeMenu(Some(now)).label(&kennel(), false),
            "Brake at 30% · Weekly"
        );
    }

    // Before kennel has the account's figures it offers no percentage it
    // can't check, only a line saying why, and still a way to turn a brake
    // off.
    #[test]
    fn with_no_figures_yet_the_brake_offers_nothing_it_cant_check() {
        let waiting = vec![(
            "Brakes show once this account's limits are known".to_string(),
            false,
        )];
        assert_eq!(brake_lines(None, None), waiting);
        let mut with_one = waiting.clone();
        with_one.extend([("-".into(), false), ("No Brake".into(), true)]);
        assert_eq!(brake_lines(Some(Brake::five_hour(20)), None), with_one);
        // Figures, but for no window a brake can go by.
        assert_eq!(
            brake_lines(None, Some(&[])),
            [(
                "This account has no 5-hour or weekly window".to_string(),
                false
            )]
        );
        // The line saying why is read in full, not greyed out.
        assert!(Item::BrakeWaiting.says_where());
    }

    // A 5-hour brake kept in tabs.json on an account that reports only a
    // week stays as it was, says it can't stop the tab, and the weekly
    // choices and "No Brake" are there to change it.
    #[test]
    fn a_saved_five_hour_brake_on_a_weekly_only_account_says_it_cant_stop_it() {
        let saved = Brake::five_hour(20);
        let lines = brake_lines(Some(saved), Some(&[BrakeWindow::Weekly]));
        let mut want = vec![
            (
                "Can't stop it: its account has no 5-hour window".to_string(),
                false,
            ),
            ("-".into(), false),
        ];
        want.extend(stops("Weekly"));
        want.extend([("-".into(), false), ("No Brake".into(), true)]);
        assert_eq!(lines, want);
        assert_eq!(
            Item::BrakeMenu(Some(saved)).label(&kennel(), false),
            "Brake at 20% · 5-Hour"
        );
        assert!(Item::BrakeMissing(BrakeWindow::FiveHour).says_where());
    }

    // Saving a folder's tabs as a set sits with moving the folder, not in
    // a group of one, and a menu with a submenu keeps the chevron's column
    // on every line.
    #[test]
    fn the_folder_menu_groups_saving_a_set_with_moving() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        kennel.new_folder("api");
        let entries = super::folder_entries(&kennel, 0);
        let at = |item: Item| {
            entries
                .iter()
                .position(|e| e.is_some_and(|(i, _)| i == item))
        };
        let save = at(Item::SaveSet).unwrap();
        assert_eq!(at(Item::MoveMenu), Some(save - 1));
        // Then the pause before deleting the folder, alone at the foot.
        assert_eq!(entries[save + 1], None);
        let drawn = lines(&entries, None, false, false, &kennel);
        assert!(super::has_chevrons(&drawn));
        let plain = vec![Some((Item::NewTab, true)), Some((Item::NewFolder, true))];
        assert!(!super::has_chevrons(&lines(
            &plain, None, false, false, &kennel
        )));
    }

    // The + button's menu: a tab or a folder, each with its key.
    #[test]
    fn the_new_menu_makes_a_tab_or_a_folder() {
        let missing = "/nonexistent/kennel-state".into();
        let (kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let menu = Menu::new_things(point(px(0.), px(0.)));
        let entries = menu.entries(&kennel);
        let labels: Vec<String> = entries
            .iter()
            .flatten()
            .map(|(item, _)| item.label(&kennel, false))
            .collect();
        assert_eq!(labels, ["New Tab…", "New Folder"]);
        assert!(
            entries
                .iter()
                .flatten()
                .all(|&(item, on)| on && !item.keys().is_empty())
        );
    }

    fn lit_at(n: usize, lit: Option<usize>) -> Vec<Line> {
        (0..n)
            .map(|i| Line {
                item: Some(Item::Rename),
                label: format!("line {i}"),
                keys: String::new(),
                detail: String::new(),
                why_off: "",
                enabled: true,
                selected: lit == Some(i),
            })
            .collect()
    }

    fn look(main: Vec<Line>, sub: Option<SubLook>) -> MenuLook {
        MenuLook {
            position: point(px(0.), px(0.)),
            anchor: super::Anchor::TopLeft,
            lines: main,
            sub,
            flip: false,
            sub_max: SUB_MAX,
            sub_bottom: 400.,
            sub_ceiling: 0.,
        }
    }

    // The brake's or the accounts' submenu opened by the keys highlights
    // its first line while the line that opened it stays lit: only the
    // submenu's line is read as focused, so no two lines claim it in one
    // frame (gpui's accessibility tree refuses that).
    #[test]
    fn one_line_is_read_as_focused_with_a_submenu_open() {
        let sub = |lit| SubLook {
            at: 2,
            lines: lit_at(3, lit),
        };
        assert_eq!(
            focused_line(&look(lit_at(4, Some(2)), None)),
            Some((false, 2))
        );
        assert_eq!(
            focused_line(&look(lit_at(4, Some(2)), Some(sub(Some(0))))),
            Some((true, 0))
        );
        // Open under the pointer with nothing in it lit yet: the line that
        // opened it is still the one.
        assert_eq!(
            focused_line(&look(lit_at(4, Some(2)), Some(sub(None)))),
            Some((false, 2))
        );
        assert_eq!(focused_line(&look(lit_at(4, None), None)), None);
    }

    // A release on the spot is a click that leaves the menu open; one after
    // a drag to a line picks it.
    #[test]
    fn letting_go_picks_a_line_only_after_a_drag() {
        let from = point(px(100.), px(100.));
        assert!(!dragged(from, from));
        assert!(!dragged(from, point(px(103.), px(102.))));
        assert!(dragged(from, point(px(100.), px(130.))));
        assert!(dragged(from, point(px(95.), px(97.))));
    }

    #[test]
    fn a_submenu_always_fits_in_the_window() {
        let clear = (8., 8.);
        // Where the menu ends up once drawn `w` wide and pushed back inside
        // the window, as snap_to_window_with_margin does.
        let placed = |x: f32, by_right: bool, w: f32, width: f32| {
            let left = if by_right { x - w } else { x };
            let left = left.min(width - clear.1 - w).max(clear.0);
            (left, left + w)
        };
        // Half a 1366 px screen, the 640 px narrowest window, and a wide
        // one; menus hanging by either edge, right up to the window's.
        for width in [640., 683., 1366.] {
            for x in [0., 40., 200., 330., 600., width - 40., width] {
                for by_right in [false, true] {
                    let (flip, max) = sub_side(x, by_right, width, clear);
                    assert!((SUB_MIN..=SUB_MAX).contains(&max));
                    for w in [MENU_WIDTH, 270., MENU_MAX] {
                        let (left, right) = placed(x, by_right, w, width);
                        let fits = if flip {
                            left - max >= SUB_CLEAR - 0.01
                        } else {
                            right + max <= width - SUB_CLEAR + 0.01
                        };
                        assert!(fits || max == SUB_MIN, "{x} {by_right} {w} {width}");
                    }
                }
            }
        }
        // A tab's menu at x 600 in half a 1366 px screen: no room for the
        // earlier sessions on the right, so it opens left.
        assert!(sub_side(600., false, 683., clear).0);
        assert_eq!(sub_side(100., false, 1366., clear), (false, SUB_MAX));
        // A menu hanging by its right edge near the window's left one is
        // pushed right, and the room on the right is counted from there.
        let (flip, max) = sub_side(40., true, 683., clear);
        assert!(!flip);
        assert!(clear.0 + MENU_MAX + max <= 683. - SUB_CLEAR + 0.01);
        // Too little room on either side: still a submenu to read.
        assert_eq!(sub_side(0., false, 200., clear).1, SUB_MIN);
    }

    // The submenu sits level with its line from where the menu's top
    // really is: a menu hanging by its bottom, or pushed up off the
    // window's bottom, starts higher than the point it hangs from.
    #[test]
    fn a_submenu_lines_up_with_its_line_however_the_menu_hangs() {
        let clear = (8., 8.);
        // Hanging by its top, room to spare: where it was asked.
        assert_eq!(menu_top(100., false, 200., 800., clear), 100.);
        // By its bottom: its height above the point.
        assert_eq!(menu_top(500., true, 200., 800., clear), 300.);
        // Run past the window's bottom: pushed up to keep clear of it.
        assert_eq!(menu_top(700., false, 200., 800., clear), 800. - 8. - 200.);
        // Above the top: down to keep clear of it.
        assert_eq!(menu_top(100., true, 200., 800., clear), 8.);
        // So for a menu pushed up to 592, a submenu for a line near its top
        // sits level with that line, and one for a line near its bottom
        // moves up only as far as the window's bottom makes it.
        let top = menu_top(700., false, 200., 800., clear);
        let bottom = 800. - clear.1 - top;
        assert_eq!(sub_top(40., 100., bottom, top - clear.0), 40.);
        assert_eq!(sub_top(150., 100., bottom, top - clear.0), 100.);
        assert_eq!(top + 100. + 100., 800. - clear.1);
        // Measured from the point it was asked for instead, as it was, the
        // submenu would have been pushed to the menu's very top.
        assert_eq!(sub_top(40., 100., 800. - clear.1 - 700., 0.), 0.);
    }

    #[test]
    fn a_submenu_near_the_bottom_moves_up_to_fit() {
        assert_eq!(sub_top(100., 200., 500., 0.), 100.);
        assert_eq!(sub_top(100., 200., 250., 0.), 50.);
        assert_eq!(sub_top(100., 400., 250., 0.), 0.);
    }

    #[test]
    fn a_tall_submenu_rises_above_the_menu_to_the_windows_top() {
        // A 949 px window, kept 8 px clear of each edge, and a menu whose
        // top was put at 590 by a right-click low down.
        let (window, clear, top) = (949., 8., 590.);
        let bottom = window - clear - top;
        let ceiling = top - clear;
        // A 650 px Move submenu opened from a line 40 px down rises above
        // the menu's top until its bottom sits at the window's bottom.
        let sub = sub_top(40., 650., bottom, ceiling);
        assert!(sub < 0.);
        assert_eq!(top + sub + 650., window - clear);
        assert!(top + sub >= clear);
        // One taller than the window stops at the window's top and is
        // drawn bottom + ceiling tall, which fits, and scrolls.
        let sub = sub_top(40., 2000., bottom, ceiling);
        assert_eq!(top + sub, clear);
        assert_eq!(top + sub + bottom + ceiling, window - clear);
        // A menu at the window's top margin has no room above it, so the
        // submenu keeps to the menu's top as before.
        assert_eq!(sub_top(40., 650., 300., 0.), 0.);
    }

    #[test]
    fn a_menu_keeps_clear_of_the_frames_margin() {
        let none = clear_of(Edges::default());
        assert_eq!([none.top, none.right, none.bottom, none.left], [px(8.); 4]);
        // kennel's own frame, tiled on the left: 10 px of margin elsewhere.
        let framed = clear_of(Edges {
            top: px(10.),
            right: px(10.),
            bottom: px(10.),
            left: px(0.),
        });
        assert_eq!(
            [framed.top, framed.right, framed.bottom, framed.left],
            [px(18.), px(18.), px(18.), px(8.)]
        );
    }

    #[test]
    fn a_letter_walks_the_lines_that_start_with_it() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let shell = TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: "/".into(),
            provider: Provider::Shell,
            session: None,
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        kennel.insert(shell, None);
        let id = kennel.tabs[0].id;
        let branches = Branches::default();
        let mut menu = Menu::new(id, point(px(0.), px(0.)));
        let label = |menu: &Menu, kennel: &Kennel| {
            let entries = menu.entries(kennel);
            let (item, _) = entries[menu.selected.unwrap()].unwrap();
            item.label(kennel, false)
        };
        assert!(menu.jump('r', &kennel, &branches));
        assert_eq!(label(&menu, &kennel), "Rename");
        assert!(menu.jump('m', &kennel, &branches));
        assert_eq!(label(&menu, &kennel), "Move");
        assert!(menu.jump('c', &kennel, &branches));
        assert_eq!(label(&menu, &kennel), "Close Tab");
        // Round to the same one again.
        assert!(menu.jump('C', &kennel, &branches));
        assert_eq!(label(&menu, &kennel), "Close Tab");
        assert!(!menu.jump('q', &kennel, &branches));
        assert_eq!(label(&menu, &kennel), "Close Tab");
        // In the open submenu a letter walks its lines; the disabled ones
        // are passed by.
        menu.open_sub(Item::MoveMenu, &kennel, &branches);
        let sub_label = |menu: &Menu, kennel: &Kennel| {
            let entries = menu.sub_entries(kennel, &branches);
            let (item, _) = entries[menu.sub_selected.unwrap()].unwrap();
            item.label(kennel, true)
        };
        assert!(menu.jump('n', &kennel, &branches));
        assert_eq!(sub_label(&menu, &kennel), "New Folder…");
        assert!(menu.jump('n', &kennel, &branches));
        assert_eq!(sub_label(&menu, &kennel), "New Workspace…");
        // Moving up and down are greyed for the only tab.
        assert!(!menu.jump('m', &kennel, &branches));
    }

    // A claude tab with every group: its menu stays about a dozen lines,
    // and what it leaves out waits in a submenu.
    #[test]
    fn a_tabs_menu_keeps_to_a_dozen_lines_and_groups_the_rest() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let index = kennel.insert(
            TabSpec {
                chosen_account: None,
                resume: None,
                name: None,
                cwd: "/".into(),
                provider: Provider::Claude,
                session: Some("0b5c8f9e-1111-4222-8333-444455556666".into()),
                folder: None,
                above: None,
                agent: None,
                note: None,
                pinned: false,
                screen: None,
                brake: None,
                forked_from: None,
                not_run: None,
                workspace: None,
                pane: None,
                account: None,
            },
            None,
        );
        let id = kennel.tabs[index].id;
        let entries = tab_entries(&kennel, index, true);
        let shown: Vec<Item> = entries.iter().flatten().map(|(item, _)| *item).collect();
        assert!(shown.len() <= 12, "{shown:?}");
        // No separator first, last or twice in a row.
        assert!(entries.first().is_some_and(Option::is_some));
        assert!(entries.last().is_some_and(Option::is_some));
        assert!(entries.windows(2).all(|w| w[0].is_some() || w[1].is_some()));
        let branches = Branches::default();
        let mut menu = Menu::new(id, point(px(0.), px(0.)));
        let mut under = |of: Item| {
            menu.sub_of = of;
            (menu.sub_entries(&kennel, &branches).into_iter().flatten())
                .map(|(item, _)| item)
                .collect::<Vec<Item>>()
        };
        assert!(under(Item::SessionMenu).contains(&Item::HandOff));
        assert!(under(Item::SessionMenu).contains(&Item::CopyResume));
        let moves = under(Item::MoveMenu);
        for item in [Item::Pin, Item::MoveUp, Item::MoveDown, Item::MoveToNew] {
            assert!(moves.contains(&item), "{item:?} in {moves:?}");
        }
        assert!(moves.contains(&Item::SpaceNew));
        let disk = under(Item::DiskMenu);
        for item in [Item::OpenInEditor, Item::OpenFolder, Item::CopyPath] {
            assert!(disk.contains(&item), "{item:?} in {disk:?}");
        }
        // Each line that opens a submenu has something in it.
        for item in shown.into_iter().filter(|i| i.opens_sub()) {
            assert!(!under(item).is_empty(), "{item:?}");
        }
    }

    #[test]
    fn the_saved_prompts_list_numbers_its_lines_and_says_which_send() {
        use crate::prompts::SavedPrompt;
        let missing = "/nonexistent/kennel-state".into();
        let (kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let list = vec![
            SavedPrompt::new("run the tests\nand fix them", false),
            SavedPrompt::new("/compact", true),
        ];
        let mut menu = Menu::prompts(7, list.clone(), None, point(px(0.), px(0.)));
        // Enter types the first one.
        assert_eq!(menu.selected, Some(0));
        let entries = menu.entries(&kennel);
        let mut drawn = lines(&entries, menu.selected, false, false, &kennel);
        super::prompt_lines(&mut drawn, &menu.prompts, true);
        let said: Vec<(String, String, String)> = drawn
            .iter()
            .filter(|l| l.item.is_some())
            .map(|l| (l.label.clone(), l.detail.clone(), l.keys.clone()))
            .collect();
        let line = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(
            said,
            vec![
                line("run the tests and fix them", "", "1"),
                line("/compact", &super::sends(), "2"),
                line("Edit Saved Prompts…", "", ""),
            ]
        );
        // A digit picks by place; past the list, or 0, picks nothing.
        assert_eq!(menu.digit("2"), Some((7, 1)));
        assert_eq!(menu.digit("3"), None);
        assert_eq!(menu.digit("0"), None);
        assert_eq!(menu.digit("x"), None);
        // A letter walks them by their own words.
        assert!(menu.jump('/', &kennel, &Branches::default()));
        assert_eq!(menu.selected, Some(1));
        assert!(menu.jump('e', &kennel, &Branches::default()));
        assert_eq!(menu.selected, Some(3));
        // In a tab's menu the digits are the tabs'.
        let mut tab_menu = Menu::new(7, point(px(0.), px(0.)));
        tab_menu.prompts = list;
        assert_eq!(tab_menu.digit("1"), None);
        // With none saved, it says so and offers the settings.
        let empty = Menu::prompts(7, Vec::new(), None, point(px(0.), px(0.)));
        let entries = empty.entries(&kennel);
        assert_eq!(
            entries,
            vec![
                Some((Item::PromptsNone, false)),
                None,
                Some((Item::PromptsManage, true))
            ]
        );
        assert_eq!(empty.selected, Some(2));
    }

    #[test]
    fn a_tab_that_isnt_running_offers_no_saved_prompts() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let shell = TabSpec {
            name: None,
            cwd: "/".into(),
            provider: Provider::Shell,
            session: None,
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
            chosen_account: None,
            resume: None,
        };
        kennel.insert(shell, None);
        let entries = tab_entries(&kennel, 0, true);
        assert!(!entries.contains(&Some((Item::PromptsMenu, true))));
    }

    // Undo changes… only where undo keeps copies, and below
    // View, out of the lead group.
    #[test]
    fn undo_is_offered_only_for_an_agent_with_undo_on() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let spec = |provider: Provider, agent: Option<&str>| TabSpec {
            name: None,
            cwd: "/".into(),
            provider,
            session: None,
            folder: None,
            above: None,
            agent: agent.map(String::from),
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
            chosen_account: None,
            resume: None,
        };
        let claude = kennel.insert(spec(Provider::Claude, None), None);
        let shell = kennel.insert(spec(Provider::Shell, None), None);
        let own = kennel.insert(spec(Provider::Shell, Some("my-agent")), None);
        let items = |index: usize, undo: bool| -> Vec<Item> {
            tab_entries(&kennel, index, undo)
                .into_iter()
                .flatten()
                .map(|(item, _)| item)
                .collect()
        };
        for index in [claude, own] {
            let on = items(index, true);
            let at = on.iter().position(|i| *i == Item::Timeline).unwrap();
            assert_eq!(on[at + 1], Item::MoveMenu, "{on:?}");
            assert!(!items(index, false).contains(&Item::Timeline));
        }
        assert!(!items(shell, true).contains(&Item::Timeline));
        // The menu reads it from the settings as it opens.
        let menu = Menu {
            undo: false,
            ..Menu::new(kennel.tabs[claude].id, point(px(0.), px(0.)))
        };
        assert!(
            !menu
                .entries(&kennel)
                .contains(&Some((Item::Timeline, true)))
        );
    }

    #[test]
    fn splitting_a_pane_is_offered_only_with_a_tab_to_put_beside_it() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let shell = TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: "/".into(),
            provider: Provider::Shell,
            session: None,
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        kennel.insert(shell.clone(), None);
        kennel.insert(shell.clone(), None);
        let on = kennel.active;
        let splits = |kennel: &Kennel| {
            super::pane_entries(kennel, on)
                .into_iter()
                .flatten()
                .filter(|(item, _)| matches!(item, Item::SplitHere(_)))
                .count()
        };
        assert_eq!(splits(&kennel), 2);
        assert!(kennel.split_pane(kennel::spaces::Side::Right, 1 - on));
        // Both tabs on screen: nothing to split in.
        assert_eq!(splits(&kennel), 0);
        kennel.insert(shell, None);
        kennel.focus_place(0);
        let on = kennel.active;
        let offered = super::pane_entries(&kennel, on)
            .into_iter()
            .flatten()
            .any(|(item, _)| matches!(item, Item::SplitHere(_)));
        assert!(offered);
    }

    // "Open Folder" is greyed for a folder that's gone, looked at once as
    // the menu opens: drawing it again asks the disk nothing.
    #[test]
    fn a_menu_looks_at_its_tabs_folder_once() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let tmp = tempfile::tempdir().unwrap();
        let cwd = tmp.path().join("work");
        std::fs::create_dir(&cwd).unwrap();
        let index = kennel.insert(
            TabSpec {
                chosen_account: None,
                resume: None,
                name: None,
                cwd: cwd.clone(),
                provider: Provider::Shell,
                session: None,
                folder: None,
                above: None,
                agent: None,
                note: None,
                pinned: false,
                screen: None,
                brake: None,
                forked_from: None,
                not_run: None,
                workspace: None,
                pane: None,
                account: None,
            },
            None,
        );
        let id = kennel.tabs[index].id;
        let open_folder = |menu: &Menu| {
            (menu
                .sub_entries(&kennel, &Branches::default())
                .into_iter()
                .flatten())
            .find(|(item, _)| *item == Item::OpenFolder)
            .map(|(_, on)| on)
        };
        let disk = |id: u64| Menu {
            sub_of: Item::DiskMenu,
            ..Menu::new(id, point(px(0.), px(0.)))
        };
        let menu = disk(id);
        assert_eq!(open_folder(&menu), Some(true));
        std::fs::remove_dir(&cwd).unwrap();
        assert_eq!(open_folder(&menu), Some(true));
        assert_eq!(open_folder(&disk(id)), Some(false));
    }

    #[test]
    fn copying_the_last_answer_is_for_claude_and_codex_tabs_and_greyed_for_other_agents() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let spec = |provider, agent: Option<&str>| TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: "/".into(),
            provider,
            session: None,
            folder: None,
            above: None,
            agent: agent.map(str::to_string),
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        for s in [
            spec(Provider::Claude, None),
            spec(Provider::Codex, None),
            spec(Provider::Shell, None),
            spec(Provider::Shell, Some("my-agent")),
        ] {
            kennel.insert(s, None);
        }
        let line = |index: usize| {
            let entries = tab_entries(&kennel, index, true);
            lines(&entries, None, false, false, &kennel)
                .into_iter()
                .find(|l| l.item == Some(Item::CopyAnswer))
                .map(|l| (l.label, l.enabled, l.why_off))
        };
        let by = |provider: Provider, agent: bool| {
            let at = kennel
                .tabs
                .iter()
                .position(|t| t.spec.provider == provider && t.spec.agent.is_some() == agent);
            line(at.unwrap())
        };
        let on = Some(("Copy Last Answer".to_string(), true, ""));
        assert_eq!(by(Provider::Claude, false), on);
        assert_eq!(by(Provider::Codex, false), on);
        assert_eq!(by(Provider::Shell, false), None);
        assert_eq!(
            by(Provider::Shell, true),
            Some((
                "Copy Last Answer".to_string(),
                false,
                "Only Claude and Codex tabs"
            ))
        );
    }

    // A tab stopped off its session's account, which no place gives: its
    // account menu resumes it there, and doesn't offer to continue there
    // from a brief as well.
    #[test]
    fn a_tab_stopped_off_its_account_resumes_there_from_its_menu() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let missing = "/nonexistent/kennel-state".into();
        let (mut kennel, _) = Kennel::load(missing, home.clone(), "/".into());
        kennel
            .add_account(kennel::accounts::Added {
                name: "work".into(),
                claude: Some("~/.claude-work".into()),
                codex: None,
            })
            .unwrap();
        let id = "0b5c8f9e-1111-4222-8333-444455556666";
        let project = home.join(".claude-work/projects/-p");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join(format!("{id}.jsonl")), "{}\n").unwrap();
        // A tab whose pick an older kennel dropped.
        let spec = TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: home.clone(),
            provider: Provider::Claude,
            session: Some(id.into()),
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        let index = kennel.insert(spec, None);
        kennel.tabs[index].spec.account = Some(home.join(".claude-work"));
        assert!(kennel.launch(index, false).is_none());
        let labels: Vec<String> =
            lines(&account_entries(&kennel, index), None, true, false, &kennel)
                .into_iter()
                .filter(|l| l.item.is_some())
                .map(|l| l.label)
                .collect();
        assert!(labels.contains(&"Resume on work".to_string()), "{labels:?}");
        assert!(
            !labels.iter().any(|l| l.starts_with("Continue on")),
            "{labels:?}"
        );
        assert!(
            labels.contains(&"New Tab on work".to_string()),
            "{labels:?}"
        );
    }

    #[test]
    fn heading_down_and_across_is_heading_for_the_submenu() {
        // Left "move to" at (0, 10); the submenu's near edge runs from
        // (100, 0) to (100, 200).
        let (from, top, bottom) = (
            point(px(0.), px(10.)),
            point(px(100.), px(0.)),
            point(px(100.), px(200.)),
        );
        assert!(in_triangle(point(px(50.), px(40.)), from, top, bottom));
        assert!(in_triangle(point(px(99.), px(190.)), from, top, bottom));
        // Straight down is for the lines below.
        assert!(!in_triangle(point(px(5.), px(60.)), from, top, bottom));
        assert!(!in_triangle(point(px(120.), px(40.)), from, top, bottom));
    }

    #[test]
    fn a_resume_command_unsets_an_empty_account_variable() {
        let var = |k: &str, v: &str| (k.to_string(), v.to_string());
        // A workspace on another account, and a folder in it back on
        // kennel's own.
        let vars = [
            var("CLAUDE_CONFIG_DIR", "/home/me/.claude-work"),
            var("GIT_AUTHOR_NAME", "Me Too"),
            var("CLAUDE_CONFIG_DIR", ""),
        ];
        assert_eq!(
            resume_vars(&vars),
            ["env", "-u", "CLAUDE_CONFIG_DIR", "GIT_AUTHOR_NAME='Me Too'"]
        );
        // The other way round, the folder's account is said once.
        let vars = [
            var("CODEX_HOME", ""),
            var("CODEX_HOME", "/home/me/.codex-b"),
        ];
        assert_eq!(resume_vars(&vars), ["CODEX_HOME=/home/me/.codex-b"]);
        // Any other empty variable stays as typed.
        assert_eq!(resume_vars(&[var("NO_COLOR", "")]), ["NO_COLOR=''"]);
    }

    #[test]
    fn quotes_only_what_the_shell_would_split() {
        assert_eq!(quote("/home/me/Coding/kennel"), "/home/me/Coding/kennel");
        assert_eq!(quote("/home/me/Open Source"), "'/home/me/Open Source'");
        assert_eq!(quote("it's"), r"'it'\''s'");
    }

    #[test]
    fn the_keys_skip_separators_and_disabled_lines() {
        let entries: Vec<Entry> = vec![
            Some((Item::Rename, true)),
            None,
            Some((Item::MoveUp, false)),
            Some((Item::Close, true)),
        ];
        assert_eq!(next_usable(&entries, None, 1), Some(0));
        assert_eq!(next_usable(&entries, Some(0), 1), Some(3));
        assert_eq!(next_usable(&entries, Some(3), 1), Some(0));
        assert_eq!(next_usable(&entries, None, -1), Some(3));
        assert_eq!(next_usable(&[None], None, 1), None);
    }
}
