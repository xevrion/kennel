use std::time::Duration;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::{self, Agent, Program};
use kennel::paths::tilde;
use kennel::sets;

use super::controls::{
    Kind, Named, Size, Slide, button_group, button_sized, empty_state, filter_field, focus_ring,
    focus_ring_at, group_part, icon, icon_button, popup_button, popup_ink, popup_line,
    popup_line_led, popup_list, quiet_action, quoted, row, segment, segmented, step_button, switch,
    tooltip, tooltip_delay, tooltip_keyed, track_well,
};
use super::forms::prose_quiet_keys;
use super::fx::SlideKey;
use super::key_changer::{self, FooterClick, KeyChanger, KeyLine};
use super::marks;
use super::palettes::{self, PALETTES, Palette};
use super::pane::{window_buttons, window_buttons_width};
use super::style::px;
use super::style::{
    DISABLED, H_BUTTON_MD, H_CTRL_MD, H_CTRL_SM, H_LIST_ROW, H_PANE_HEADER, H_SEGMENTED,
    H_SETTING_ROW, ICON, ICON_LG, ICON_SM, ICON_XS, INSET_X, ISLAND_GAP, R_BAR, R_CARD, R_MD,
    R_PANE, R_SM, S2, S4, S6, S8, S10, S12, S16, S20, S24, S32, S40, Type, TypeExt, W_POPUP,
    design,
};
use super::swatch::mini_window;
use super::theme::{self, Elevation, Tokens};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::assets;
use crate::brake;
use crate::keys;
use crate::platform::{self, System};
use crate::prefs::{
    self, AccentChoice, CursorChoice, FONT_MAX, FONT_MIN, INTERFACE_SIZES, LINE_HEIGHTS, ListState,
    OptionAsMeta, Prefs, RunawayAt, SCROLLBACKS, SleepAfter, THEME_DARK, THEME_LIGHT, ThemeChoice,
    UndoCap,
};
use crate::terminal;

// The page: a nav down the left on the sidebar's plane, the settings
// scrolling on the island beside it in one column, centred, no wider than
// COLUMN, PAGE_X in from the island's sides.
pub(super) const NAV: f32 = 240.;
const NAV_ROW: f32 = H_LIST_ROW;
const COLUMN: f32 = 800.;
const PAGE_X: f32 = S32;
// How far down the pane an empty filter's note sits.
const EMPTY_TOP: f32 = 120.;
// The room above every section's heading but the first, inside the
// heading, marking where the last section ended. A jump to a section
// scrolls past it, so every heading lands where the first one sits.
const SECTION_GAP: f32 = S32;
// The room over the first section's heading, at the pane's top.
const PANE_TOP: f32 = S8;
// Theme cards: as many of this width as fit side by side, and how tall the
// window in each one is.
const CARD: f32 = 168.;
// The page's column holds four of them side by side.
const _: () = assert!(COLUMN + S12 >= 4. * (CARD + S12));
const PREVIEW: f32 = 104.;
const CARD_LABEL: f32 = 32.;
// The accent swatches, and the hover groups their rings answer to. They
// sit SWATCH_GAP apart, so the chosen one's ring, 4 px out, keeps 16 px
// from its neighbours.
const SWATCH: f32 = 22.;
const SWATCH_GAP: f32 = S20;
const _: () = assert!(SWATCH_GAP - S4 >= S16);
const ACCENT_GROUPS: [&str; 6] = [
    "accent-blue",
    "accent-cyan",
    "accent-green",
    "accent-yellow",
    "accent-red",
    "accent-magenta",
];
// The font size between its steppers, wide enough for "32 px".
const READOUT: f32 = 52.;
// A stepper held down steps again after REPEAT_AFTER, then every
// REPEAT_EVERY until it is let go or the size reaches its end.
const REPEAT_AFTER: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(80);
// The ids of what the keys' heading offers on a key's line, at most two.
const KEY_FOOTER: [&str; 2] = ["settings-key-first", "settings-key-second"];
// The most choices "new tabs run" shows as segments: Claude, Codex and a
// shell. Past that, with an agent of your own, a row of segments would
// wrap, so it becomes a pop-up button.
const SEGMENTS_MAX: usize = 3;
// The switches, by the names flip knows them by.
pub(super) const SWITCHES: [&str; 23] = [
    "cursor-blink",
    "sidebar",
    "asleep",
    "confirm",
    "sleep-tight",
    "keep-running",
    "tray",
    "notify",
    "sound",
    "badge",
    "mini",
    "claude-usage",
    "auto-continue",
    "tips",
    "keep-awake",
    "keep-screens",
    "pick-up",
    "undo",
    "loop-stop",
    "plain-click",
    "elsewhere",
    "changes",
    "getting-started",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Appearance,
    Terminal,
    Tabs,
    Notifications,
    Usage,
    Undo,
    Agents,
    Accounts,
    Keys,
    About,
}

impl Section {
    const ALL: [Section; 10] = [
        Section::Appearance,
        Section::Terminal,
        Section::Tabs,
        Section::Notifications,
        Section::Usage,
        Section::Undo,
        Section::Agents,
        Section::Accounts,
        Section::Keys,
        Section::About,
    ];

    // A section by its label, appearance when there is none such.
    #[cfg(debug_assertions)]
    pub fn named(label: &str) -> Section {
        Section::ALL
            .into_iter()
            .find(|s| s.label().eq_ignore_ascii_case(label))
            .unwrap_or(Section::Appearance)
    }

    fn label(self) -> &'static str {
        match self {
            Section::Appearance => "Appearance",
            Section::Terminal => "Terminal",
            Section::Tabs => "Tabs",
            Section::Notifications => "Notifications",
            Section::Usage => "Usage",
            Section::Undo => "Undo",
            Section::Agents => "Agents",
            Section::Accounts => "Accounts",
            Section::Keys => "Keys",
            Section::About => "About",
        }
    }

    // Its mark in the nav. Every row has one, so the labels share an edge.
    fn icon(self) -> &'static str {
        match self {
            Section::Appearance => "icons/palette.svg",
            Section::Terminal => "icons/square-terminal.svg",
            Section::Tabs => "icons/panel-left.svg",
            Section::Notifications => "icons/bell.svg",
            Section::Usage => "icons/chart-pie.svg",
            Section::Undo => assets::HISTORY,
            Section::Agents => "icons/bot.svg",
            Section::Accounts => assets::USER,
            Section::Keys => assets::KEYBOARD,
            Section::About => "icons/info.svg",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Setting {
    Folder,
    Mode,
    Accent,
    InterfaceSize,
    FontFamily,
    FontSize,
    LineHeight,
    Cursor,
    CursorBlink,
    Scrollback,
    DarkThemes,
    LightThemes,
    NewTabsRun,
    Sidebar,
    HideAsleep,
    ConfirmClose,
    SleepIdle,
    SleepTight,
    Runaway,
    KeepRunning,
    Tray,
    Notify,
    Sound,
    Badge,
    Mini,
    RemindAfter,
    ClaudeUsage,
    AutoContinue,
    AwayBrake,
    AwayAfter,
    Reserve,
    LoopStop,
    Agents,
    Accounts,
    Prompts,
    Sets,
    GettingStarted,
    Tips,
    KeepAwake,
    KeepScreens,
    Editor,
    PlainClick,
    ProgramCopy,
    ResumePrograms,
    OptionAsMeta,
    PickUp,
    Elsewhere,
    RowChanges,
    TwoLineRows,
    Undo,
    UndoCap,
    UndoExclude,
    UndoCovers,
    Keys,
    Version,
    Footprint,
    Themes,
}

// Which pop-up list is open: the terminal's fonts, the agents to add, or
// what new tabs run once there are more than SEGMENTS_MAX to pick from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PopupList {
    Font,
    Agents,
    Programs,
}

// What a stepper on the page steps.
#[derive(Clone, Copy)]
enum Stepper {
    Interface,
    Font,
}

// One line of the page: where it lives, what it says, and the other words
// someone might search it by. A key in the words is written {id}, by its
// id in keys.rs, so it reads as the key you have now, and the words about
// it go in [brackets] with it, to go when keys.json takes the key away.
struct Entry {
    setting: Setting,
    section: Section,
    label: &'static str,
    // One short line under the label. `more` is only searched: what else
    // the row is about, in the words someone might look for it by.
    description: &'static str,
    more: &'static str,
    keywords: &'static str,
}

const ENTRIES: &[Entry] = &[
    Entry {
        setting: Setting::Mode,
        section: Section::Appearance,
        label: "Mode",
        description: "System follows your desktop's light or dark setting",
        more: "",
        keywords: "theme appearance dark light system",
    },
    Entry {
        setting: Setting::Accent,
        section: Section::Appearance,
        label: "Accent",
        description: "The active tab, focus and buttons",
        more: "The theme's own, or one of its colors",
        keywords: "color colour highlight theme",
    },
    Entry {
        setting: Setting::InterfaceSize,
        section: Section::Appearance,
        label: "Interface size",
        description: "Text and controls across Kennel[: {interface-bigger} bigger][, {interface-smaller} smaller][, {interface-reset} resets]",
        more: "",
        keywords: "scale zoom ui size bigger smaller sidebar text dpi",
    },
    // The description names kennel's own pick when drawn
    // (font_family_description).
    Entry {
        setting: Setting::FontFamily,
        section: Section::Terminal,
        label: "Font",
        description: "",
        more: "",
        keywords: "terminal font family typeface monospace mono",
    },
    Entry {
        setting: Setting::FontSize,
        section: Section::Terminal,
        label: "Font size",
        description: "The terminal's text[: {zoom-in} bigger][, {zoom-out} smaller][, {zoom-reset} resets]",
        more: "",
        keywords: "terminal zoom text font size bigger smaller",
    },
    Entry {
        setting: Setting::LineHeight,
        section: Section::Terminal,
        label: "Line height",
        description: "Room between rows, by the font's own height. Above 1.0, box lines show gaps.",
        more: "Above 1.0, box lines show gaps between rows",
        keywords: "terminal line height spacing leading rows",
    },
    Entry {
        setting: Setting::Cursor,
        section: Section::Terminal,
        label: "Cursor",
        description: "Where the program in the tab doesn't choose its own",
        more: "",
        keywords: "terminal cursor shape block bar beam underline caret",
    },
    Entry {
        setting: Setting::CursorBlink,
        section: Section::Terminal,
        label: "Blink the cursor",
        description: "It stops 10 seconds after your last key",
        more: "It never blinks with reduce motion on",
        keywords: "terminal cursor blink blinking caret",
    },
    Entry {
        setting: Setting::Scrollback,
        section: Section::Terminal,
        label: "Scrollback",
        description: "Lines each tab keeps. 10,000 of a 200-column tab take about 48 MB once full.",
        more: "More takes more memory: 10,000 lines of a 200-column tab are about 48 MB once full",
        keywords: "terminal scrollback history lines buffer memory scroll back",
    },
    // Only on a Mac (see the filter in blocks).
    Entry {
        setting: Setting::OptionAsMeta,
        section: Section::Terminal,
        label: "Use Option as Meta",
        description: "Like Alt elsewhere: ⌥B sends Esc B",
        more: "Off, Option types characters like é. One side leaves the other for typing.",
        keywords: "terminal option alt meta keyboard mac esc accents typing",
    },
    // Its more names this system's link click when drawn
    // (plain_click_description); the keywords find it by either.
    Entry {
        setting: Setting::PlainClick,
        section: Section::Terminal,
        label: "Open links with a plain click",
        description: "Links, files at a line and images open on a click",
        more: "",
        keywords: "terminal links url browser open click cmd ctrl hyperlink path mouse",
    },
    Entry {
        setting: Setting::Editor,
        section: Section::Terminal,
        label: "Editor",
        description: "Opens a click on src/foo.rs:42 and the tab's folder",
        more: "{file} {line} {col} are filled in",
        keywords: "terminal editor ide open files folder path line click code cursor zed sublime jetbrains idea xcode nvim vim visual",
    },
    Entry {
        setting: Setting::ProgramCopy,
        section: Section::Terminal,
        label: "Let programs copy to the clipboard",
        description: "What Vim, tmux or Codex copy lands on the clipboard, over SSH too. They can't read it.",
        more: "Also over SSH. They can't read it.",
        keywords: "terminal clipboard copy yank osc 52 ssh vim nvim tmux paste",
    },
    Entry {
        setting: Setting::ResumePrograms,
        section: Section::Terminal,
        label: "Bring back programs that say how to resume",
        description: "A shell tab starts Neovim, Helix and the like again where they left off",
        more: "Only programs Kennel trusts start. The command is kept in tabs.json. Turning it on reaches tabs started after.",
        keywords: "terminal resume restore restart relaunch program shell nvim vim hx lazygit htop btop session osc 7577 reopen",
    },
    Entry {
        setting: Setting::DarkThemes,
        section: Section::Appearance,
        label: "Dark theme",
        description: "",
        more: "",
        keywords: "theme color colour palette appearance gallery",
    },
    Entry {
        setting: Setting::LightThemes,
        section: Section::Appearance,
        label: "Light theme",
        description: "",
        more: "",
        keywords: "theme color colour palette appearance gallery",
    },
    Entry {
        setting: Setting::NewTabsRun,
        section: Section::Tabs,
        label: "New tabs run",
        description: "What the new tab dialog starts on",
        more: "",
        keywords: "claude codex shell agent program default[ {new-tab}]",
    },
    Entry {
        setting: Setting::Sidebar,
        section: Section::Tabs,
        label: "Show the sidebar",
        description: "The button at its top[, or {toggle-sidebar}]",
        more: "",
        keywords: "sidebar hide panel",
    },
    Entry {
        setting: Setting::TwoLineRows,
        section: Section::Tabs,
        label: "Show a second line on tab rows",
        description: "Folder, branch, memory and note under each name",
        more: "Off, rows take one line each",
        keywords: "sidebar row rows line lines two second compact dense path branch folder memory note details",
    },
    Entry {
        setting: Setting::RowChanges,
        section: Section::Tabs,
        label: "Show uncommitted changes on rows",
        description: "What a Claude or Codex tab's folder has left uncommitted, from Git",
        more: "On the second line, for Claude and Codex tabs",
        keywords: "changes uncommitted diff git dirty lines files added removed row sidebar",
    },
    Entry {
        setting: Setting::HideAsleep,
        section: Section::Tabs,
        label: "Hide sleeping tabs",
        description: "The tab you're on always shows[. {hide-sleeping} hides or shows them.]",
        more: "",
        keywords: "asleep sidebar exited",
    },
    Entry {
        setting: Setting::Elsewhere,
        section: Section::Tabs,
        label: "Show sessions running elsewhere",
        description: "Claude and Codex sessions open in another terminal, at the foot of the sidebar",
        more: "At the foot of the sidebar",
        keywords: "elsewhere outside other terminal editor live sessions sidebar",
    },
    Entry {
        setting: Setting::ConfirmClose,
        section: Section::Tabs,
        label: "Ask before closing a running tab",
        description: "",
        more: "",
        keywords: "confirm close[ {close-tab}]",
    },
    Entry {
        setting: Setting::KeepRunning,
        section: Section::Tabs,
        label: "Keep agents running when the window is closed",
        // Workspace::how_to_quit says it, as it knows whether there is a
        // tray, and the search reads it there.
        description: "",
        more: "",
        keywords: "close window quit background tray sidebar",
    },
    Entry {
        setting: Setting::SleepIdle,
        section: Section::Tabs,
        label: "Put idle tabs to sleep after",
        description: "Skips the tab you're on and any that are busy",
        more: "",
        keywords: "asleep memory idle",
    },
    Entry {
        setting: Setting::SleepTight,
        section: Section::Tabs,
        label: "Put idle tabs to sleep when memory is low",
        description: "Longest idle first, never one at work, waiting, or with text you haven't sent",
        more: "Never the tab you're on, one at work or waiting, a shell, or one with text you haven't sent",
        keywords: "asleep memory ram pressure swap low tight freeze",
    },
    Entry {
        setting: Setting::KeepScreens,
        section: Section::Tabs,
        label: "Show where sleeping tabs stopped",
        description: "Keeps each one's last screen on disk until it wakes or closes",
        more: "",
        keywords: "asleep screen card disk privacy",
    },
    Entry {
        setting: Setting::Runaway,
        section: Section::Tabs,
        label: "Warn when a tab uses more memory than",
        description: "Its row is marked and you're told once. Nothing is stopped for you.",
        more: "Or when it averages 80% of a core for 5 minutes while idle, never under 40%. Nothing is stopped for you.",
        keywords: "runaway memory ram cpu leak heavy warn notify notification limit",
    },
    Entry {
        setting: Setting::KeepAwake,
        section: Section::Tabs,
        label: "Keep the computer awake while agents work",
        description: "The screen still locks, and closing the lid still sleeps",
        more: "The screen still locks, and closing the lid still sleeps",
        keywords: "suspend power laptop lid battery inhibit",
    },
    Entry {
        setting: Setting::PickUp,
        section: Section::Tabs,
        label: "Offer yesterday's sessions when Kennel starts",
        description: "Once a day, the sessions no tab has, back with one key",
        more: "",
        keywords: "pick up resume continue left off yesterday sessions library start",
    },
    Entry {
        setting: Setting::Sets,
        section: Section::Tabs,
        label: "Project sets",
        description: "A folder's tabs, saved from its menu, to open again from the new tab dialog",
        more: "Opened again from the new tab dialog",
        keywords: "set sets template project layout workspace save open tabs folder",
    },
    Entry {
        setting: Setting::GettingStarted,
        section: Section::Tabs,
        label: "Getting Started",
        description: "The first keys, ticked off at the foot of the sidebar",
        more: "",
        keywords: "getting started onboarding tour checklist learn keys",
    },
    Entry {
        setting: Setting::Tips,
        section: Section::Tabs,
        label: "Show tips",
        description: "A one-time note when something new happens",
        more: "Like a tab waiting on you",
        keywords: "tips hints onboarding learn",
    },
    Entry {
        setting: Setting::Notify,
        section: Section::Notifications,
        label: "Notify when a background tab finishes",
        description: "Or when it waits on you. Click to jump to it.",
        more: "",
        keywords: "notification notifications desktop waiting",
    },
    Entry {
        setting: Setting::Sound,
        section: Section::Notifications,
        label: "Play a sound when a tab finishes or needs you",
        description: platform::alert::SOUND_IS,
        more: "",
        keywords: "sound chime beep audio alert waiting finished play hear",
    },
    Entry {
        setting: Setting::Badge,
        section: Section::Notifications,
        label: platform::alert::COUNT_IS,
        description: platform::alert::COUNT_SHOWS,
        more: "",
        keywords: "badge count dock taskbar icon flash launcher waiting",
    },
    Entry {
        setting: Setting::Tray,
        section: Section::Notifications,
        label: crate::notify::TRAY_SETTING,
        description: "What waits on you, a new tab and quit. From the next start.",
        more: "Where the panel has one. From the next start.",
        keywords: "tray panel system tray indicator status icon menu bar quit",
    },
    Entry {
        setting: Setting::Mini,
        section: Section::Notifications,
        label: "Show the mini window",
        description: "A small window of the tabs waiting, working and finished[. {mini-window} shows or hides it.]",
        more: "It stays open while you use other apps",
        keywords: "mini window always on top float overlay corner waiting list",
    },
    Entry {
        setting: Setting::RemindAfter,
        section: Section::Notifications,
        label: "Remind me of a tab still waiting after",
        description: "One more notification, saying what the agent asks",
        more: "A snoozed tab waits for its snooze to end[. {snooze-tab} snoozes.]",
        keywords: "reminder remind nudge waiting snooze notification",
    },
    Entry {
        setting: Setting::ClaudeUsage,
        section: Section::Usage,
        label: "Show Claude usage",
        description: "Read from the status line of Claude tabs started from now on[. {show-usage} shows it.]",
        more: "Claude tabs started from now on tell Kennel through it",
        keywords: "limits usage status line cost context",
    },
    Entry {
        setting: Setting::AutoContinue,
        section: Section::Usage,
        label: "Continue tabs when the limit resets",
        description: "Kennel types “continue” once the usage limit resets",
        more: "Off, the tab's header offers it",
        keywords: "usage limit reset resume continue rate plan",
    },
    Entry {
        setting: Setting::AwayBrake,
        section: Section::Usage,
        label: "While you're away, stop any tab past",
        description: "By Kennel's estimate of its 5-hour share. Esc, then sleep. Its session is kept.",
        more: "Kennel presses Esc, then puts it to sleep if it goes on. Its session is kept.",
        keywords: "brake limit usage plan window overnight stop runaway tokens share",
    },
    Entry {
        setting: Setting::AwayAfter,
        section: Section::Usage,
        label: "You're away after",
        description: "No key or click for this long",
        more: "In Kennel, or on a Mac in any app, or a locked screen where Kennel can tell",
        keywords: "away idle brake overnight lock screen",
    },
    Entry {
        setting: Setting::Reserve,
        section: Section::Usage,
        label: "Keep the end of the 5-hour window for you",
        description: "Background tabs stop once the account has used the rest, never the one you're in",
        more: "Never the one you're in. Esc first, then sleep if it goes on. Its session is kept.",
        keywords: "brake reserve limit usage plan window keep save background stop tokens",
    },
    Entry {
        setting: Setting::LoopStop,
        section: Section::Usage,
        label: "Stop a tab stuck in a loop",
        description: "When its agent's same call fails 8 turns in a row",
        more: "With nothing else between. Kennel presses Esc, then puts it to sleep if it goes on. Never the tab you're in. Its session is kept.",
        keywords: "brake loop stuck retry runaway failing repeat stop tokens",
    },
    Entry {
        setting: Setting::Undo,
        section: Section::Undo,
        label: "Keep copies so agents' changes can be undone",
        description: "Before an agent works, Kennel copies its tab's folder[. {timeline} opens the tab's timeline.]",
        more: "",
        keywords: "undo restore rewind snapshot backup copy timeline rm reset deleted files lost",
    },
    Entry {
        setting: Setting::UndoCap,
        section: Section::Undo,
        label: "Room for each folder's copies",
        description: "Older copies thin out first, then the oldest go, to stay under it",
        more: "",
        keywords: "undo size cap disk space limit snapshots storage",
    },
    Entry {
        setting: Setting::UndoExclude,
        section: Section::Undo,
        label: "Leave out",
        description: "Patterns like a .gitignore's, with commas between. *.key also matches a Mac's slide decks.",
        more: "What the folder's own .gitignore leaves out, .git and files over 50 MB are never copied. Slide decks saved as .key on a Mac match *.key, so take it off to keep them.",
        keywords: "undo exclude ignore gitignore pattern node_modules build keys ssh pem slides presentation",
    },
    Entry {
        setting: Setting::UndoCovers,
        section: Section::Undo,
        label: "What it covers",
        description: "The files under each agent tab's folder, kept in Kennel's own folder. Nothing outside it.",
        more: "Kept in Kennel's own folder. Not databases or anything outside the tab's folder, and never your whole home folder.",
        keywords: "undo covers database outside privacy clear delete disk",
    },
    Entry {
        setting: Setting::Agents,
        section: Section::Agents,
        label: "Agents",
        description: "Any coding CLI in a tab",
        more: "",
        keywords: "cli command preset custom your own opencode aider gemini",
    },
    Entry {
        setting: Setting::Accounts,
        section: Section::Accounts,
        label: "Accounts",
        description: "A folder of its own for each Claude or Codex account",
        more: "You sign in inside a tab on it",
        keywords: "account accounts login sign in plan max team seat claude_config_dir codex_home profile switch default",
    },
    Entry {
        setting: Setting::Prompts,
        section: Section::Agents,
        label: "Saved prompts",
        description: "Typed into a tab from its menu[ or with {saved-prompts}]",
        more: "As a paste would go. Only those set to press Enter after them are sent.",
        keywords: "prompt prompts snippet snippets canned message template reuse compact type send paste",
    },
    // Every action in keys.rs is a line under it (key_changer.rs), found by
    // its name and its keys too.
    Entry {
        setting: Setting::Keys,
        section: Section::Keys,
        label: "Keys",
        description: "Click an action, or pick it from the keyboard, then press its new key. \
                      Saved in keys.json.",
        more: "",
        keywords: "keyboard shortcuts shortcut hotkeys keybindings bindings bind rebind change \
                   reset keymap keys.json",
    },
    Entry {
        setting: Setting::Version,
        section: Section::About,
        label: "Version",
        description: "",
        more: "",
        keywords: "about release kennel",
    },
    // Who made the themes in use and under what license, which the
    // galleries' cards say on hover (theme_credits).
    Entry {
        setting: Setting::Themes,
        section: Section::About,
        label: "Themes",
        description: "",
        more: "",
        keywords: "theme themes credit credits license licence author made by palette port",
    },
    // The description names the folder when drawn (folder_description).
    Entry {
        setting: Setting::Folder,
        section: Section::About,
        label: "Settings folder",
        description: "",
        more: "",
        keywords: "config configuration folder file json saved location finder explorer files",
    },
    // The figures under it come from footprint.rs, which also writes its
    // line, since what memory counts differs by system.
    Entry {
        setting: Setting::Footprint,
        section: Section::About,
        label: "Footprint",
        description: "What Kennel and your running tabs use now",
        more: "",
        keywords: "memory ram cpu startup start speed footprint performance usage markdown \
                   copy share benchmark",
    },
];

impl Entry {
    fn matches(&self, query: &str) -> bool {
        [self.label, self.description, self.more, self.keywords]
            .iter()
            .any(|text| keys::fill(text).to_lowercase().contains(query))
    }

    fn description(&self) -> String {
        keys::fill(self.description)
    }
}

// What the settings page keeps while it is open.
pub struct SettingsPage {
    pub(super) filter: Entity<InputState>,
    // The settings pane; with it focused, the arrow keys walk the theme
    // cards, or the list of keys, once tab or a click has put them there.
    pub(super) gallery: FocusHandle,
    // The card the arrow keys are on.
    pub(super) cursor: Option<&'static str>,
    // The theme card under the pointer, whose name its gallery's heading
    // shows.
    hovered: Option<&'static str>,
    // The list of keys, and its own place for the arrow keys.
    pub(super) keys: KeyChanger,
    // Tab stops where the theme cards and the list of keys sit in the page,
    // on the first gallery's heading and on the keys' row. Tab onto one
    // gives the arrow keys to the cards or the list (enter_cards,
    // enter_keys), and tab from there goes on from it.
    pub(super) cards_stop: FocusHandle,
    pub(super) keys_stop: FocusHandle,
    // A theme is showing that isn't saved: enter keeps it, esc puts the
    // saved one back, and so does closing the page.
    // The themes picked when the page opened, which lead their galleries
    // until it closes, so yours is the first card you see, and picking
    // another moves no card under the pointer.
    leads: [&'static str; 2],
    previewing: bool,
    pub(super) scroll: ScrollHandle,
    // The section a nav click went to and where that left the pane: the
    // nav shows it until anything (the wheel, the scrollbar, the arrow keys)
    // moves the pane from there.
    jumped: Option<(Section, f32)>,
    // A section to scroll to once the pane has been drawn as it now is.
    opening_at: Option<Section>,
    // Where each section starts and which row each card sits in, among the
    // pane's children as last drawn, for the nav and the arrow keys.
    starts: Vec<(Section, usize)>,
    card_rows: Vec<(&'static str, usize)>,
    columns: usize,
    // Every theme's window in small, in PALETTES' order.
    previews: Vec<Entity<ThemePreview>>,
    // A font size stepper held down, stepping on a timer until let go.
    repeat: Option<Task<()>>,
    // While set, the footprint's button says "Copied" (footprint.rs).
    pub(super) copied: Option<Task<()>>,
    // Adding or renaming an account (account_setting.rs).
    pub(super) account_form: Option<super::account_setting::AccountForm>,
    // The terminal font's list while it is open, with the line the pointer
    // or the arrow keys are on; whether the frame being drawn has its
    // button, and where the list is scrolled.
    pub(super) popup: Option<usize>,
    popup_list: PopupList,
    popup_drawn: bool,
    popup_scroll: ScrollHandle,
    _changes: Subscription,
    _blur: Subscription,
    _landing: [Subscription; 2],
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> SettingsPage {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
        let changes = cx.subscribe(&filter, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(Overlay::Settings(page)) = &mut this.overlay {
                    page.jumped = None;
                    page.scroll.set_offset(point(px(0.), px(0.)));
                    // The gallery heading names the card under the pointer
                    // only while the filter still shows it.
                    let query = page.query(cx);
                    let shown = |id| {
                        galleries(false, &query, &[])
                            .iter()
                            .any(|(_, cards)| cards.iter().any(|p| p.id == id))
                    };
                    if page.hovered.is_some_and(|id| !shown(id)) {
                        page.hovered = None;
                    }
                }
                cx.notify();
            }
        });
        // A preview lasts while the cards have the keys: tab or a click
        // elsewhere puts the saved theme back, and stops waiting for a key.
        let gallery = cx.focus_handle();
        let blur = cx.on_blur(&gallery, window, |this, window, cx| {
            if let Some(Overlay::Settings(page)) = &mut this.overlay {
                page.keys.leave();
            }
            this.end_preview(window, cx)
        });
        let cards_stop = cx.focus_handle().tab_stop(true);
        let keys_stop = cx.focus_handle().tab_stop(true);
        let landing = [
            cx.on_focus(&cards_stop, window, |this, window, cx| {
                this.enter_cards(window, cx)
            }),
            cx.on_focus(&keys_stop, window, |this, window, cx| {
                this.enter_keys(window, cx)
            }),
        ];
        SettingsPage {
            filter,
            gallery,
            cursor: None,
            hovered: None,
            keys: KeyChanger::new(cx),
            cards_stop,
            keys_stop,
            previewing: false,
            leads: [THEME_DARK, THEME_LIGHT],
            scroll: ScrollHandle::new(),
            jumped: None,
            opening_at: None,
            starts: Vec::new(),
            card_rows: Vec::new(),
            columns: 3,
            previews: PALETTES
                .iter()
                .map(|p| cx.new(|_| ThemePreview(p)))
                .collect(),
            repeat: None,
            copied: None,
            account_form: None,
            popup: None,
            popup_list: PopupList::Font,
            popup_drawn: false,
            popup_scroll: ScrollHandle::new(),
            _changes: changes,
            _blur: blur,
            _landing: landing,
        }
    }

    pub fn focus(&self, cx: &App) -> FocusHandle {
        self.filter.focus_handle(cx)
    }

    fn query(&self, cx: &App) -> String {
        self.filter.read(cx).value().trim().to_lowercase()
    }

    fn preview(&self, p: &Palette) -> AnyElement {
        let index = PALETTES.iter().position(|q| q.id == p.id).unwrap_or(0);
        self.previews[index]
            .clone()
            .cached(StyleRefinement::default().size_full())
            .into_any_element()
    }

    // A control below or above the pane's edge scrolls into view, by the
    // block of the page that holds it as last drawn.
    pub(super) fn reveal_focused(&self, window: &Window) {
        if let Some(at) = focused_block(window) {
            self.scroll.scroll_to_item(at);
        }
    }

    // Scrolls a section's heading to the top of the pane, its title as far
    // down as the first section's sits, or as near as the page's end
    // allows, by where it was last drawn.
    fn jump(&mut self, section: Section) {
        let Some(y) = self.jump_target(section) else {
            return;
        };
        self.scroll.set_offset(point(px(0.), px(y)));
        self.jumped = Some((section, y));
    }

    // Where the pane scrolls to for a jump to a section.
    fn jump_target(&self, section: Section) -> Option<f32> {
        let &(_, at) = self.starts.iter().find(|(s, _)| *s == section)?;
        let heading = self.scroll.bounds_for_item(at)?;
        Some(landing(
            at == 0,
            design(heading.top() - self.scroll.bounds().top()),
            design(self.scroll.max_offset().y),
        ))
    }

    // A section jumped to stays where it landed while what is above it
    // changes size, as the accounts do once they are found, until anything
    // else moves the pane. Whether it had to move.
    fn hold_jump(&mut self) -> bool {
        let Some((section, y)) = self.jumped else {
            return false;
        };
        if (design(self.scroll.offset().y) - y).abs() >= 1. {
            return false;
        }
        match self.jump_target(section) {
            Some(want) if (want - y).abs() >= 1. => {
                self.jump(section);
                true
            }
            _ => false,
        }
    }

    // Whether a section's title has gone up under the page's header, which
    // then names the section in its place, so one title shows at a time.
    fn title_passed(&self, section: Section) -> bool {
        let Some(&(_, at)) = self.starts.iter().find(|(s, _)| *s == section) else {
            return false;
        };
        let Some(heading) = self.scroll.bounds_for_item(at) else {
            return false;
        };
        let above = if at == 0 { S16 } else { S16 + SECTION_GAP };
        let middle = above + Type::Title.metrics().1 / 2.;
        design(heading.top() + self.scroll.offset().y) + middle < design(self.scroll.bounds().top())
    }

    // Whether any of a section is in view, by where the pane was last drawn
    // (see `in_view`).
    pub(super) fn shows(&self, section: Section) -> bool {
        let offset = self.scroll.offset().y;
        let pane = self.scroll.bounds();
        let top = |at: usize| {
            self.scroll
                .bounds_for_item(at)
                .map(|b| design(b.top() + offset))
        };
        let Some(i) = self.starts.iter().position(|(s, _)| *s == section) else {
            return false;
        };
        let next = self.starts.get(i + 1).map(|&(_, at)| top(at));
        in_view(
            top(self.starts[i].1),
            next,
            design(pane.top()),
            design(pane.bottom()),
        )
    }

    // The section at the top of the pane: the last one whose heading has
    // reached it, or the last of all once the page is scrolled to its end.
    fn current(&self) -> Section {
        if let Some(section) = self.opening_at {
            return section;
        }
        let offset = self.scroll.offset().y;
        if let Some((section, y)) = self.jumped
            && (design(offset) - y).abs() < 1.
        {
            return section;
        }
        let max = self.scroll.max_offset().y;
        let last = self.starts.last().map(|(s, _)| *s);
        if max > px(0.) && offset <= -max + px(1.) {
            return last.unwrap_or(Section::Appearance);
        }
        let top = self.scroll.bounds().top() + px(S24 * 2.);
        self.starts
            .iter()
            .take_while(|(_, at)| {
                self.scroll
                    .bounds_for_item(*at)
                    .is_some_and(|b| b.top() + offset <= top)
            })
            .last()
            .map_or(Section::Appearance, |(s, _)| *s)
    }
}

// The pane's offset that puts a section's title where the first one sits
// with the page at its top, from where its heading is laid out below the
// pane's top (`top`, unscrolled). Every title then lands at one height:
// the first section's heading starts PANE_TOP down and has no gap above
// it; the others carry SECTION_GAP inside them, which scrolls up out of
// sight. Kept within the page's ends (`max`).
fn landing(first: bool, top: f32, max: f32) -> f32 {
    let gap = if first { 0. } else { SECTION_GAP };
    (PANE_TOP - gap - top).max(-max).min(0.)
}

// How far Done moves in from the right edge of the header's column, in
// an island `island` wide over a column `inner` wide, to keep S8 clear of
// window buttons `buttons` wide that kennel draws at the header's end
// (S8 in from it). Nothing while the column ends short of them, so on a
// wide window Done stays in line with the cards' controls.
fn done_clear(island: f32, inner: f32, buttons: f32) -> f32 {
    if buttons <= 0. {
        return 0.;
    }
    let done_end = (island + inner) / 2. - INSET_X;
    let room = island - S8 - buttons - S8;
    (done_end - room).max(0.)
}

// Each block of the page says where it is, so the block holding the keys
// can be told from the keys' context (focused_block).
const BLOCK: &str = "SettingsBlock";

fn block_context(at: usize) -> KeyContext {
    let mut context = KeyContext::default();
    context.add(BLOCK);
    context.set("at", at.to_string());
    context
}

fn focused_block(window: &Window) -> Option<usize> {
    window
        .context_stack()
        .iter()
        .rev()
        .find(|context| context.contains(BLOCK))
        .and_then(|context| context.get("at")?.parse().ok())
}

// A theme's window in small as a view of its own, drawn cached: the 32 of
// them are most of the page, and none of them changes while a busy tab's
// spinner redraws the window around them. Each draws its own palette, never
// the active theme, so nothing ever needs to tell one to draw again.
struct ThemePreview(&'static Palette);

impl Render for ThemePreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        mini_window(self.0, theme::derived(self.0.id), 0., PREVIEW).size_full()
    }
}

// Whether a section shows in a pane from `pane_top` to `pane_bottom`: its
// heading starts above the pane's foot, and the next section's heading, when
// there is a next section, is below the pane's top. A heading not laid out
// yet is None: the section's own means nothing shows, and the next one's
// counts as below.
fn in_view(
    heading: Option<f32>,
    next: Option<Option<f32>>,
    pane_top: f32,
    pane_bottom: f32,
) -> bool {
    let starts_above_foot = heading.is_some_and(|y| y < pane_bottom);
    let next_below_top = next.is_none_or(|next| next.is_none_or(|y| y > pane_top));
    starts_above_foot && next_below_top
}

// The page as drawn: its rows, where each section starts among them, and
// which row each theme card sits in.
struct Blocks {
    blocks: Vec<AnyElement>,
    starts: Vec<(Section, usize)>,
    card_rows: Vec<(&'static str, usize)>,
}

// The page's blocks as they are pushed. A run of settings rows is drawn as
// one card, but each row stays a block of its own, since the scroll and the
// keys find a row by its place on the page: each row's wrapper takes the
// card's fill and sides, the first its top and the last its foot. A row is
// held until the next block shows whether it was the last.
struct Page<'a> {
    blocks: Vec<AnyElement>,
    held: Option<Held>,
    t: &'a Tokens,
}

// A card's row not pushed yet: whether it is the card's first, and whether
// the card is a list (the keys), whose rows light under the pointer.
struct Held {
    el: AnyElement,
    first: bool,
    list: bool,
}

impl<'a> Page<'a> {
    fn new(t: &'a Tokens) -> Page<'a> {
        Page {
            blocks: Vec::new(),
            held: None,
            t,
        }
    }

    // Whether the next row starts a card, so it draws no line above it.
    fn starts_card(&self) -> bool {
        self.held.is_none()
    }

    fn row(&mut self, el: AnyElement) {
        self.add(el, false);
    }

    fn rows(&mut self, els: impl IntoIterator<Item = AnyElement>) {
        for el in els {
            self.row(el);
        }
    }

    // A row of a list card, which runs to the card's sides so its fill
    // under the pointer has room round the words.
    fn list_row(&mut self, el: AnyElement) {
        self.add(el, true);
    }

    fn add(&mut self, el: AnyElement, list: bool) {
        let first = match self.held.take() {
            Some(before) => {
                self.blocks.push(card_part(before, false, self.t));
                false
            }
            None => true,
        };
        self.held = Some(Held { el, first, list });
    }

    // The place the next row or block takes, leaving a held row held.
    fn next_at(&self) -> usize {
        self.blocks.len() + usize::from(self.held.is_some())
    }

    // A block outside any card: a heading, a gallery, the words over the
    // list of keys.
    fn push(&mut self, el: AnyElement) {
        self.close();
        self.blocks.push(el);
    }

    fn close(&mut self) {
        if let Some(held) = self.held.take() {
            self.blocks.push(card_part(held, true, self.t));
        }
    }

    // Where the next block goes, once the card before it is closed.
    fn len(&mut self) -> usize {
        self.close();
        self.blocks.len()
    }

    fn done(mut self) -> Vec<AnyElement> {
        self.close();
        self.blocks
    }
}

// One row of a settings card: the raised plane and the card's edge on its
// sides, 12 px in so a row's own line above it is inset on both sides; the
// first row carries the card's top and the last its foot, with the raised
// plane's drops under it. Those drops are pulled in by their blur, so they
// show only below the foot: cast from the last row alone at full size they
// would halo its sides and the row above, which no other row has. A list's rows
// are 4 px in, with 4 px over the first and under the last, so a lit row's
// fill sits inside the card's corners.
fn card_part(held: Held, last: bool, t: &Tokens) -> AnyElement {
    let Held { el, first, list } = held;
    let drops: Vec<BoxShadow> = t
        .shadow(Elevation::Raised)
        .into_iter()
        .filter(|s| !s.inset && s.blur_radius > px(0.))
        .map(|s| BoxShadow {
            spread_radius: s.spread_radius - s.blur_radius,
            ..s
        })
        .collect();
    div()
        .flex_none()
        .flex()
        .flex_col()
        .px(px(if list { S4 } else { INSET_X }))
        .bg(t.raised)
        .border_x_1()
        .border_color(t.edge)
        .when(first, |el| el.border_t_1().rounded_t(px(R_CARD)))
        .when(first && list, |el| el.pt(px(S4)))
        .when(last, |el| {
            el.border_b_1().rounded_b(px(R_CARD)).shadow(drops)
        })
        .when(last && list, |el| el.pb(px(S4)))
        .child(el)
        .into_any_element()
}

// The theme galleries as shown: the side in use first, each holding the
// cards the filter leaves, led by the theme in `leads` for its side.
// Typing a theme's name finds its card.
fn galleries(dark_now: bool, query: &str, leads: &[&str]) -> Vec<(bool, Vec<&'static Palette>)> {
    [dark_now, !dark_now]
        .into_iter()
        .map(|dark| {
            let setting = if dark {
                Setting::DarkThemes
            } else {
                Setting::LightThemes
            };
            let whole = query.is_empty()
                || ENTRIES
                    .iter()
                    .any(|e| e.setting == setting && e.matches(query));
            let mut cards: Vec<&'static Palette> = PALETTES
                .iter()
                .filter(|p| p.dark == dark)
                .filter(|p| {
                    whole
                        || p.name.to_lowercase().contains(query)
                        || p.id.replace('-', " ").contains(query)
                })
                .collect();
            if let Some(at) = cards.iter().position(|p| leads.contains(&p.id)) {
                let lead = cards.remove(at);
                cards.insert(0, lead);
            }
            (dark, cards)
        })
        .filter(|(_, cards)| !cards.is_empty())
        .collect()
}

// The pick for one side, as theme::resolve reads it: a theme this version
// doesn't have means kennel's own.
fn picked(prefs: &Prefs, dark: bool) -> &'static Palette {
    let (id, fallback) = if dark {
        (&prefs.theme_dark, THEME_DARK)
    } else {
        (&prefs.theme_light, THEME_LIGHT)
    };
    palettes::by_id(id)
        .or_else(|| palettes::by_id(fallback))
        .unwrap_or(&PALETTES[0])
}

// Where an arrow key takes the cursor among the galleries, laid out
// `columns` to a row: left and right run on through the cards, up and down
// keep the column and cross from one gallery into the next.
fn moved(galleries: &[Vec<&'static str>], columns: usize, at: &str, key: &str) -> &'static str {
    let columns = columns.max(1);
    let Some((g, i)) = galleries
        .iter()
        .enumerate()
        .find_map(|(g, ids)| ids.iter().position(|id| *id == at).map(|i| (g, i)))
    else {
        return galleries
            .first()
            .and_then(|ids| ids.first())
            .copied()
            .unwrap_or(PALETTES[0].id);
    };
    let len = |g: usize| galleries[g].len();
    let last_row = |g: usize| (len(g) - 1) / columns;
    let (g, i) = match key {
        "left" if i > 0 => (g, i - 1),
        "left" if g > 0 => (g - 1, len(g - 1) - 1),
        "right" if i + 1 < len(g) => (g, i + 1),
        "right" if g + 1 < galleries.len() => (g + 1, 0),
        "up" if i >= columns => (g, i - columns),
        "up" if g > 0 => {
            let row = last_row(g - 1) * columns;
            (g - 1, (row + i % columns).min(len(g - 1) - 1))
        }
        "down" if i + columns < len(g) => (g, i + columns),
        // A short last row below: its last card.
        "down" if i / columns < last_row(g) => (g, len(g) - 1),
        "down" if g + 1 < galleries.len() => (g + 1, (i % columns).min(len(g + 1) - 1)),
        _ => (g, i),
    };
    galleries[g][i]
}

// A few things worth changing, each saved the moment it changes.
impl Workspace {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        // Every switch starts at rest: one flipped by its key while the page
        // was closed would otherwise slide across as it opens.
        self.fx.knobs.clear();
        let mut page = SettingsPage::new(window, cx);
        page.leads = [picked(&self.prefs, true).id, picked(&self.prefs, false).id];
        self.open_overlay(Overlay::Settings(Box::new(page)), window, cx);
        self.find_accounts(cx);
    }

    // Opens settings at one section: "set up agents" on a card.
    pub(super) fn open_settings_at(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.open_settings(window, cx);
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.opening_at = Some(section);
        }
    }

    // A nav row scrolls to its section. One the filter hides empties the
    // filter first, and is scrolled to once the whole page is back.
    fn settings_nav(&mut self, section: Section, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return;
        };
        if page.starts.iter().any(|(s, _)| *s == section) {
            page.jump(section);
        } else {
            page.opening_at = Some(section);
            let filter = page.filter.clone();
            filter.update(cx, |filter, cx| filter.set_value("", window, cx));
        }
        cx.notify();
    }

    // Puts the saved theme back if the gallery was showing another; called
    // whenever the page closes or gives way to another dialog.
    pub(super) fn end_preview(&mut self, window: &Window, cx: &mut App) {
        if let Some(Overlay::Settings(page)) = &mut self.overlay
            && page.previewing
        {
            page.previewing = false;
            theme::apply(&self.prefs, window.appearance(), cx);
            cx.refresh_windows();
        }
    }

    // Esc: a preview goes back to the saved theme, then the filter empties;
    // only after that does the page close.
    pub(super) fn settings_escape(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        if self.close_popup(cx) || self.key_list_escape(cx) {
            return true;
        }
        let in_use = theme::resolve(&self.prefs, window.appearance());
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return false;
        };
        if page.previewing {
            // The cursor goes back to the theme in use, if the filter shows
            // it, and the arrow keys carry on from there.
            let shown = galleries(in_use.dark, &page.query(cx), &page.leads)
                .iter()
                .any(|(_, cards)| cards.iter().any(|p| p.id == in_use.id));
            if shown {
                page.cursor = Some(in_use.id);
                page.reveal_cursor();
            }
            self.end_preview(window, cx);
            cx.notify();
            return true;
        }
        if !page.query(cx).is_empty() {
            let filter = page.filter.clone();
            filter.update(cx, |filter, cx| filter.set_value("", window, cx));
            return true;
        }
        false
    }

    // Enter on a card keeps it, and on a key's line waits for its new key.
    // In the filter it does nothing, since what it found is already on the
    // page; anywhere else it closes the page.
    pub(super) fn settings_enter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        if self.popup_enter(window, cx) {
            return true;
        }
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return false;
        };
        if page.filter.focus_handle(cx).is_focused(window) {
            return true;
        }
        if page.keys.cursor.is_some() && page.gallery.is_focused(window) {
            self.key_list_enter(cx);
            return true;
        }
        match page.cursor {
            Some(id) if page.gallery.is_focused(window) => {
                self.pick_theme(id, window, cx);
                true
            }
            _ => false,
        }
    }

    // Tab and shift+tab go from the filter through every control on the
    // page in order and back to it. The theme cards and the list of keys
    // are stops where they sit (cards_stop, keys_stop), and tab from either
    // goes on from there.
    pub(super) fn settings_tab(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.close_popup(cx);
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return;
        };
        if page.gallery.is_focused(window) {
            let from = if page.keys.cursor.is_some() {
                page.keys_stop.clone()
            } else {
                page.cards_stop.clone()
            };
            page.cursor = None;
            page.keys.leave();
            window.focus(&from, cx);
        }
        self.tab_within(forward, window, cx);
        if let Some(Overlay::Settings(page)) = &self.overlay {
            page.reveal_focused(window);
        }
        cx.notify();
    }

    // Down goes to the themes from anywhere but the cards and the list of
    // keys, which have the arrow keys, as "Browse Themes" beside the first gallery says.
    pub(super) fn settings_down(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        if self.popup_step(1, cx) {
            return true;
        }
        match &self.overlay {
            Some(Overlay::Settings(page)) if !page.gallery.is_focused(window) => {
                self.enter_cards(window, cx);
                true
            }
            _ => false,
        }
    }

    // The arrow keys go to the theme cards, on the theme in use, or the
    // first card the search left.
    pub(super) fn enter_cards(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let dark_now = theme::resolve(&self.prefs, window.appearance()).dark;
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return;
        };
        let query = page.query(cx);
        let chosen = galleries(dark_now, &query, &page.leads)
            .first()
            .map(|(dark, cards)| {
                let pick = picked(&self.prefs, *dark).id;
                if cards.iter().any(|p| p.id == pick) {
                    pick
                } else {
                    cards[0].id
                }
            });
        if chosen.is_none() {
            return;
        }
        page.keys.leave();
        page.cursor = chosen;
        page.reveal_cursor();
        let gallery = page.gallery.clone();
        window.focus(&gallery, cx);
        cx.notify();
    }

    // The arrow keys go to the list of keys, on the line they were on last.
    fn enter_keys(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return;
        };
        page.cursor = None;
        if !page.keys.enter() {
            return;
        }
        let gallery = page.gallery.clone();
        window.focus(&gallery, cx);
        self.reveal_key_cursor();
        cx.notify();
    }

    // Arrow keys on the gallery: the cursor moves and, on the side in use,
    // the whole app shows the theme under it until enter keeps it or esc
    // puts the saved one back. A card on the other side is its own preview:
    // showing it everywhere would show a theme enter can't keep in use.
    pub(super) fn gallery_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let in_use = theme::resolve(&self.prefs, window.appearance());
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return;
        };
        let Some(at) = page.cursor else {
            return;
        };
        let query = page.query(cx);
        let shown: Vec<Vec<&'static str>> = galleries(in_use.dark, &query, &page.leads)
            .into_iter()
            .map(|(_, cards)| cards.iter().map(|p| p.id).collect())
            .collect();
        let next = moved(&shown, page.columns, at, key);
        if next == at {
            return;
        }
        page.cursor = Some(next);
        page.reveal_cursor();
        let same_side = palettes::by_id(next).is_some_and(|p| p.dark == in_use.dark);
        if same_side && next != in_use.id {
            page.previewing = true;
            theme::preview(next, cx);
            cx.refresh_windows();
        } else if page.previewing {
            page.previewing = false;
            theme::apply(&self.prefs, window.appearance(), cx);
            cx.refresh_windows();
        } else {
            cx.notify();
        }
    }

    // Saves a theme as its side's pick and shows what is now in use: the
    // pick itself, unless the desktop is on the other side.
    fn pick_theme(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(palette) = palettes::by_id(id) else {
            return;
        };
        if palette.dark {
            self.prefs.theme_dark = id.to_string();
        } else {
            self.prefs.theme_light = id.to_string();
        }
        self.apply_theme(window, cx);
    }

    // Shows and saves what the prefs now say. Whatever the gallery was
    // previewing is over: the mode or accent clicked replaces it.
    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.previewing = false;
        }
        theme::apply(&self.prefs, window.appearance(), cx);
        self.save_prefs();
        cx.refresh_windows();
    }

    // A switch flipped by a click (or a demo step), by its name.
    pub(super) fn flip(
        &mut self,
        name: &'static str,
        window: &Window,
        cx: &mut Context<Workspace>,
    ) {
        match name {
            "sidebar" => {
                let shown = self.sidebar_mode(window) != SidebarMode::Hidden;
                return self.set_sidebar(!shown, cx);
            }
            "asleep" => return self.set_hide_asleep(!self.kennel.hide_asleep, false, cx),
            "confirm" => self.prefs.confirm_close = !self.prefs.confirm_close,
            "sleep-tight" => {
                self.prefs.sleep_tight = !self.prefs.sleep_tight;
                self.sync_tight(cx);
            }
            "keep-running" => self.prefs.keep_running = !self.prefs.keep_running,
            "tray" => self.prefs.tray = !self.prefs.tray,
            "notify" => self.prefs.notify = !self.prefs.notify,
            "sound" => self.prefs.sound = !self.prefs.sound,
            // The workspace's notify has ui/badge.rs count again.
            "badge" => self.prefs.badge = !self.prefs.badge,
            // It saves whether it is up itself, once the window opens or
            // closes, which can't happen while this window is being updated.
            "mini" => {
                let this = cx.entity();
                cx.defer(move |cx| Workspace::toggle_mini(&this, cx));
                return;
            }
            "claude-usage" => self.prefs.claude_usage = !self.prefs.claude_usage,
            "tips" => self.prefs.onboarding.tips = !self.prefs.onboarding.tips,
            // Back from its first item, or put away without a word, since
            // the switch says it.
            "getting-started" => {
                return match self.prefs.onboarding.list == ListState::Showing {
                    true => self.hide_getting_started(false, cx),
                    false => self.show_getting_started(cx),
                };
            }
            "pick-up" => self.prefs.pick_up = !self.prefs.pick_up,
            "elsewhere" => return self.set_elsewhere(!self.prefs.elsewhere, cx),
            "changes" => return self.set_row_changes(!self.prefs.row_changes, cx),
            "two-line-rows" => return self.set_two_line_rows(!self.prefs.two_line_rows, cx),
            "auto-continue" => {
                self.prefs.auto_continue = !self.prefs.auto_continue;
                if self.prefs.auto_continue {
                    self.resume.stalls.arm_all();
                    self.schedule_resume(cx);
                }
            }
            "keep-awake" => {
                self.prefs.keep_awake = !self.prefs.keep_awake;
                self.sync_awake(cx);
            }
            "keep-screens" => return self.set_keep_screens(!self.prefs.keep_screens, cx),
            "cursor-blink" => {
                self.prefs.cursor_blink = !self.prefs.cursor_blink;
                self.restyle_terminals(cx);
            }
            "plain-click" => {
                self.prefs.plain_click = !self.prefs.plain_click;
                cx.set_global(crate::terminal::PlainClick(self.prefs.plain_click));
            }
            "program-copy" => self.prefs.program_copy = !self.prefs.program_copy,
            "resume-programs" => return self.set_resume_programs(!self.prefs.resume_programs, cx),
            "undo" => {
                self.prefs.undo = !self.prefs.undo;
                self.sync_keeping(cx);
            }
            "loop-stop" => {
                self.prefs.loop_stop = !self.prefs.loop_stop;
                if !self.prefs.loop_stop {
                    self.brake_release(brake::Why::Loop);
                }
                self.read_shares(cx);
                self.check_brakes(cx);
            }
            _ => return,
        }
        self.save_prefs();
        cx.notify();
    }

    // What esc does now, which the header's button says and does: put the
    // saved theme back, clear the search, stop waiting for a key, or close.
    fn settings_esc_label(&self, query: &str) -> &'static str {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return "Done";
        };
        if let Some(esc) = self.key_footer_esc() {
            esc
        } else if page.previewing {
            "Go Back"
        } else if !query.is_empty() {
            "Clear Search"
        } else {
            "Done"
        }
    }

    // What a gallery's heading offers beside it: "Browse Themes" on the
    // first, which gives the cards the arrow keys, and "Keep" on the one
    // the arrow keys are in while the theme there isn't the one saved.
    fn gallery_actions(
        &self,
        dark: bool,
        first: bool,
        gallery_focused: bool,
        window: &Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return div().into_any_element();
        };
        let in_use = theme::resolve(&self.prefs, window.appearance());
        let cursor = page
            .cursor
            .filter(|_| gallery_focused)
            .and_then(palettes::by_id);
        let keep = cx.listener(|this, _, window, cx| {
            let cursor = match &this.overlay {
                Some(Overlay::Settings(page)) => page.cursor,
                _ => None,
            };
            if let Some(id) = cursor {
                this.pick_theme(id, window, cx);
            }
        });
        let action = match cursor {
            Some(p) if p.dark == dark && page.previewing => {
                Some(quiet_action("settings-keep", "Keep", Some("enter".into()), t).on_click(keep))
            }
            Some(p)
                if p.dark == dark
                    && p.dark != in_use.dark
                    && picked(&self.prefs, p.dark).id != p.id =>
            {
                let label = if p.dark {
                    "Keep for Dark"
                } else {
                    "Keep for Light"
                };
                Some(quiet_action("settings-keep", label, Some("enter".into()), t).on_click(keep))
            }
            None if first && !gallery_focused => Some(
                quiet_action("settings-browse", "Browse Themes", Some("down".into()), t)
                    .on_click(cx.listener(|this, _, window, cx| this.enter_cards(window, cx))),
            ),
            _ => None,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .children(action)
            .into_any_element()
    }

    // What enter and backspace do on the key the arrow keys are on, beside
    // reset all over the list. Reset all's own offer is its button.
    fn key_actions(
        &self,
        gallery_focused: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        // Only while the list has the keys, so they never name a line
        // scrolled out of sight.
        if !gallery_focused {
            return Vec::new();
        }
        self.key_footer()
            .into_iter()
            .filter(|(_, _, click)| !matches!(click, FooterClick::ResetAll))
            .zip(KEY_FOOTER)
            .map(|((combo, label, click), id)| {
                quiet_action(id, label, Some(combo.to_string()), t)
                    .on_click(cx.listener(move |this, _, _, cx| this.key_footer_click(click, cx)))
                    .into_any_element()
            })
            .collect()
    }

    pub(super) fn render_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let viewport = window.viewport_size();
        let margin = crate::platform::window::margins(window);
        // The page's column: the island right of the nav, less its gap
        // and the column's padding, and never wider than reads well.
        let island = design(viewport.width - margin.left - margin.right) - NAV - ISLAND_GAP;
        let inner = (island - 2. * PAGE_X).min(COLUMN);
        let columns = (((inner + S12) / (CARD + S12)).floor() as usize).max(1);
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return div().into_any_element();
        };
        // The font's button says it was drawn as the blocks are built.
        page.popup_drawn = false;
        let query = page.query(cx);
        let filter_focused = page.filter.focus_handle(cx).is_focused(window);
        let gallery_focused = page.gallery.is_focused(window);

        let Blocks {
            blocks,
            starts,
            card_rows,
        } = self.settings_blocks(&query, columns, gallery_focused, &t, window, cx);
        let empty = blocks.is_empty();
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return div().into_any_element();
        };
        // The nav reads where sections were last drawn; when the rows change
        // (the filter), one more frame lets it catch up.
        let settled = page.starts == starts;
        if !settled {
            window.request_animation_frame();
        }
        page.columns = columns;
        page.starts = starts;
        page.card_rows = card_rows;
        // Opened at a section: scrolled there once the pane has been drawn
        // with these rows, since the scroll handle measures from where it
        // was last drawn.
        if let Some(section) = page.opening_at {
            if settled && page.scroll.bounds().size.height > px(0.) {
                page.opening_at = None;
                page.jump(section);
            } else {
                window.request_animation_frame();
            }
        }
        if page.hold_jump() {
            window.request_animation_frame();
        }
        // A list whose button the filter took away goes with it.
        if !page.popup_drawn {
            page.popup = None;
        }
        let popup_open = page.popup.is_some();
        let current = page.current();
        let titled = (!empty && page.title_passed(current)).then(|| current.label());
        let present: Vec<Section> = page.starts.iter().map(|(s, _)| *s).collect();
        let scroll = page.scroll.clone();
        // Rows scrolled up under the header get a line between them and it.
        let scrolled = !empty && scroll.offset().y < px(0.);
        let filter = page.filter.clone();
        let gallery = page.gallery.clone();

        let nav_rows = Section::ALL.map(|section| {
            let selected = !empty && section == current;
            let found = present.contains(&section);
            // At rest a section reads in the quiet tone and lifts to the
            // primary one under the pointer and where you are; one the
            // filter left nothing of is disabled. The picked section keeps
            // its weight, like the sidebar's open row: its lifted fill says
            // it, and the label doesn't shift.
            let group = SharedString::from(format!("settings-nav-{}", section as usize));
            let (text, mark) = match selected {
                true => (t.text_primary, t.text_primary),
                false => (t.text_secondary, t.text_secondary),
            };
            let lit = t.text_primary;
            row(("settings-nav", section as usize), selected, NAV_ROW, &t)
                .group(group.clone())
                .gap(px(S10))
                .px(px(S10))
                .typ(Type::Body)
                .text_color(text)
                .when(!found, |el| el.opacity(DISABLED))
                .child(icon(section.icon(), ICON, mark).when(found, |el| {
                    el.group_hover(group.clone(), move |s| s.text_color(lit))
                }))
                .child(
                    div()
                        .when(found, |el| {
                            el.group_hover(group.clone(), move |s| s.text_color(lit))
                        })
                        .child(section.label()),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.settings_nav(section, window, cx)),
                )
        });
        let csd = matches!(window.window_decorations(), Decorations::Client { .. });
        let title_bar = csd || self.title_inset > Pixels::ZERO;
        // Only where kennel draws the window's buttons itself.
        let caption = &self.caption;
        #[allow(unused_mut)]
        let (start, mut end) = (caption.start.clone(), caption.end.clone());
        #[cfg(debug_assertions)]
        if end.is_empty() && super::demo::CAPTION_END.load(std::sync::atomic::Ordering::Relaxed) {
            end = vec![
                WindowButton::Minimize,
                WindowButton::Maximize,
                WindowButton::Close,
            ];
        }
        // The nav's top is the title bar, with the system's window buttons
        // (the Mac's traffic lights, or those kennel draws) where the
        // sidebar's header has them.
        let nav_top = div()
            .id("settings-title")
            .flex()
            .flex_none()
            .items_center()
            .h(px(H_PANE_HEADER))
            .pl(self.title_inset.max(px(S12)))
            .when(!start.is_empty(), |el| {
                el.child(window_buttons(&start, caption.maximized, &t))
            });
        let nav_top = match title_bar {
            true => super::chrome::moves_window(nav_top, cx).into_any_element(),
            false => nav_top.into_any_element(),
        };
        let nav = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(NAV))
            .h_full()
            .child(nav_top)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px(px(S12))
                    .pb(px(S12))
                    .child(filter_field(&filter, "Filter settings", filter_focused, &t))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(S2))
                            .mt(px(S16))
                            .id("settings-nav")
                            .list_box("Sections")
                            .children(nav_rows),
                    ),
            );

        let esc = self.settings_esc_label(&query);
        // The header's small step, so it sits in the 36 px header with room
        // round it, as the pane header's buttons do.
        let done = button_sized("settings-esc", esc, Kind::Secondary, Size::Sm, &t)
            .tooltip(tooltip_keyed(esc, "esc"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                if !this.key_footer_cancel(cx) && !this.settings_escape(window, cx) {
                    this.close_overlay(window, cx);
                }
            }));
        // The page's header holds the page's column, as the pane under it
        // does: once the section's own title has scrolled up under it, the
        // section's name on the column's left edge, in line with the words
        // on the cards, and the way out on its right edge, in line with the
        // cards' controls, where a desktop's own settings keep it. Window
        // buttons kennel draws on the right keep their place at the
        // header's end, and only Done moves in, when the window is narrow
        // enough that it would reach them.
        let clear = done_clear(island, inner, window_buttons_width(end.len()));
        let done = done.mr(px(clear));
        let column = div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .px(px(PAGE_X))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S12))
                    .w_full()
                    .max_w(px(COLUMN))
                    .px(px(INSET_X))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Title)
                            .text_color(t.text_primary)
                            .children(titled),
                    )
                    .child(done),
            );
        let header = div()
            .id("settings-header")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .h(px(H_PANE_HEADER))
            .pr(px(S8))
            .border_b_1()
            .border_color(if scrolled {
                t.divider
            } else {
                transparent_black()
            })
            .child(column)
            .when(!end.is_empty(), |el| {
                el.child(window_buttons(&end, caption.maximized, &t))
            });
        let header = match title_bar {
            true => super::chrome::moves_window(header, cx).into_any_element(),
            false => header.into_any_element(),
        };

        let body = if empty {
            div()
                .flex()
                .flex_1()
                .justify_center()
                .pt(px(EMPTY_TOP))
                .child(empty_state(
                    "icons/search.svg",
                    format!("No setting matches {}", quoted(&query)),
                    "Try a word like theme, sleep or agents",
                    &t,
                ))
                .into_any_element()
        } else {
            // The scrollbar runs down the island's whole right edge, beside
            // everything that scrolls, as a desktop's own pages have it.
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(super::scroll::elastic(
                    "settings-band",
                    &scroll,
                    div()
                        .id("settings-pane")
                        .track_focus(&gallery)
                        .size_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .px(px(PAGE_X))
                        .pt(px(PANE_TOP))
                        .pb(px(S40))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                            let key = e.keystroke.key.as_str();
                            if e.keystroke.modifiers.modified() {
                                return;
                            }
                            // The font's list, while it is open, has the
                            // arrows before the cards and the keys do. Up
                            // comes here; down is the Down action's
                            // (settings_down).
                            let step = match key {
                                "up" => -1,
                                "down" => 1,
                                _ => 0,
                            };
                            if step != 0 && this.popup_step(step, cx) {
                                return cx.stop_propagation();
                            }
                            // Space uses the lit line, as enter does. Only
                            // while the pane itself has the keys (the list
                            // opened by the pointer): on the button, space is
                            // its keyboard click, which does the same.
                            if key == "space"
                                && this.settings_pane_focused(window)
                                && this.popup_enter(window, cx)
                            {
                                return cx.stop_propagation();
                            }
                            if this.key_list_key(key, cx) {
                                return cx.stop_propagation();
                            }
                            if !matches!(key, "up" | "down" | "left" | "right") {
                                return;
                            }
                            this.gallery_key(key, window, cx);
                            cx.stop_propagation();
                        }))
                        .children(blocks.into_iter().enumerate().map(|(at, block)| {
                            // Tab, landing on a control in this block, scrolls
                            // to it (settings_tab). Never shrunk to fit the
                            // page: a squeezed block let the theme cards
                            // spill over the heading under them. Each is the
                            // column's width, centred in the island.
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .w_full()
                                .max_w(px(COLUMN))
                                .key_context(block_context(at))
                                .child(block)
                        })),
                ))
                .vertical_scrollbar(&scroll)
                .into_any_element()
        };
        // The knobs travel on the sidebar's clock, which only ticks while
        // something asks for frames.
        if self.fx.moving() {
            window.request_animation_frame();
        }
        // While the font's list is open, a press anywhere else on the page
        // only closes it, and the wheel moves nothing under it, as with a
        // menu. The list is drawn later, above this.
        let catcher = popup_open.then(|| {
            div()
                .id("popup-catcher")
                .absolute()
                .inset_0()
                .occlude()
                .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                    this.close_popup(cx);
                    cx.stop_propagation();
                }))
        });
        // The nav on the sidebar's plane and the page on the panes' island
        // beside it, as the window is laid out with settings closed.
        let page = div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .rounded(px(R_PANE))
            .child(header)
            .child(body)
            .into_any_element();
        div()
            .relative()
            .flex()
            .size_full()
            .bg(t.bg_chrome)
            .child(nav)
            .child(super::chrome::island(page, false, None, title_bar, &t, cx))
            .children(catcher)
            .into_any_element()
    }

    // Every row the filter leaves, each a child of the scrolling pane.
    fn settings_blocks(
        &mut self,
        query: &str,
        columns: usize,
        gallery_focused: bool,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Blocks {
        let dark_now = theme::resolve(&self.prefs, window.appearance()).dark;
        let leads = match &self.overlay {
            Some(Overlay::Settings(page)) => page.leads,
            _ => [THEME_DARK, THEME_LIGHT],
        };
        let shown = galleries(dark_now, query, &leads);
        let (cards_stop, keys_stop) = match &self.overlay {
            Some(Overlay::Settings(page)) => (page.cards_stop.clone(), page.keys_stop.clone()),
            _ => {
                return Blocks {
                    blocks: Vec::new(),
                    starts: Vec::new(),
                    card_rows: Vec::new(),
                };
            }
        };
        let first_gallery = shown.first().map(|(dark, _)| *dark);
        let mut blocks = Page::new(t);
        let mut starts = Vec::new();
        let mut card_rows = Vec::new();
        let mut key_rows = Vec::new();
        let actions = key_changer::shown_actions(
            query,
            query.is_empty()
                || ENTRIES
                    .iter()
                    .any(|e| e.setting == Setting::Keys && e.matches(query)),
        );
        for section in Section::ALL {
            let mut entries: Vec<&Entry> = ENTRIES
                .iter()
                .filter(|e| e.section == section)
                .filter(|e| e.setting != Setting::OptionAsMeta || platform::SYSTEM == System::Mac)
                .filter(|e| e.setting != Setting::ResumePrograms || kennel::platform::can_resume())
                .filter(|e| match e.setting {
                    Setting::DarkThemes => shown.iter().any(|(dark, _)| *dark),
                    Setting::LightThemes => shown.iter().any(|(dark, _)| !*dark),
                    Setting::Keys => !actions.is_empty(),
                    _ => {
                        query.is_empty()
                            || e.matches(query)
                            || self.agent_matches(e, query)
                            || self.account_matches(e, query)
                            || self.quit_hint_matches(e, query)
                    }
                })
                .collect();
            if entries.is_empty() {
                continue;
            }
            // The gallery in use comes before the other one.
            if !dark_now {
                let dark = entries
                    .iter()
                    .position(|e| e.setting == Setting::DarkThemes);
                let light = entries
                    .iter()
                    .position(|e| e.setting == Setting::LightThemes);
                if let (Some(d), Some(l)) = (dark, light) {
                    entries.swap(d, l);
                }
            }
            starts.push((section, blocks.len()));
            let top = blocks.len() == 0;
            blocks.push(self.section_heading(section, top, t));
            let mut first = true;
            for entry in entries {
                match entry.setting {
                    Setting::DarkThemes | Setting::LightThemes => {
                        let dark = entry.setting == Setting::DarkThemes;
                        let Some((_, cards)) = shown.iter().find(|(d, _)| *d == dark) else {
                            continue;
                        };
                        let actions = self.gallery_actions(
                            dark,
                            first_gallery == Some(dark),
                            gallery_focused,
                            window,
                            t,
                            cx,
                        );
                        let header = self.gallery_header(entry, dark, dark_now, first, actions, t);
                        let header = if first_gallery == Some(dark) {
                            stop(header, "cards-stop", &cards_stop, "Themes").into_any_element()
                        } else {
                            header
                                .id(entry.label)
                                .named_group(entry.label)
                                .into_any_element()
                        };
                        blocks.push(header);
                        for chunk in cards.chunks(columns) {
                            for p in chunk {
                                card_rows.push((p.id, blocks.len()));
                            }
                            let row = self.card_row(chunk, columns, gallery_focused, t, cx);
                            blocks.push(row.into_any_element());
                        }
                        first = false;
                    }
                    Setting::Agents => {
                        for el in self.agent_rows(t, cx) {
                            blocks.row(el);
                        }
                    }
                    // The heading above already says "Accounts", so its
                    // line goes over the card, as the keys' does, and the
                    // card is the accounts alone.
                    Setting::Accounts => {
                        let words =
                            intro_row(entry.description(), false, div().into_any_element(), t);
                        blocks.push(words.id(entry.label).into_any_element());
                        blocks.rows(self.account_setting_rows(window, t, cx));
                    }
                    Setting::Keys => {
                        let (words, error) = self.keys_description(entry.description());
                        let control = div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S8))
                            .children(self.key_actions(gallery_focused, t, cx))
                            .child(self.reset_all_control(gallery_focused, t, cx))
                            .into_any_element();
                        if key_changer::lines(&actions).first() == Some(&KeyLine::ResetAll) {
                            key_rows.push((KeyLine::ResetAll, blocks.len()));
                        }
                        let row = intro_row(words, error, control, t);
                        blocks.push(stop(row, "keys-stop", &keys_stop, "Keys").into_any_element());
                        for (line, el) in self.key_lines(&actions, gallery_focused, t, cx) {
                            key_rows.push((line, blocks.next_at()));
                            blocks.list_row(el);
                        }
                    }
                    setting => {
                        let control = self.control(setting, entry.label, window, t, cx);
                        // Whether there is a tray to quit from is only known
                        // while kennel runs.
                        let description = match setting {
                            Setting::KeepRunning => self.how_to_quit(),
                            Setting::Footprint => self.footprint_description(),
                            Setting::PlainClick => plain_click_description(),
                            Setting::FontFamily => font_family_description(),
                            Setting::Folder => self.folder_description(),
                            Setting::Themes => self.theme_credits(),
                            _ => entry.description(),
                        };
                        // Read as one: the label names the control beside it.
                        let starts_card = blocks.starts_card();
                        let words = Words {
                            label: entry.label,
                            description: description.into(),
                        };
                        blocks.row(
                            setting_row(words, control, starts_card, t)
                                .id(entry.label)
                                .named_group(entry.label)
                                .into_any_element(),
                        );
                        if setting == Setting::Footprint {
                            blocks.rows(self.footprint_rows(t, cx));
                        }
                        if setting == Setting::Sets {
                            blocks.rows(self.set_rows(t, cx));
                        }
                        if setting == Setting::Prompts {
                            blocks.rows(self.prompt_rows(t, cx));
                        }
                        first = false;
                    }
                }
            }
        }
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.keys.drawn = key_rows;
            // The line the arrow keys were on is gone (reset all, once every
            // key is kennel's own again): they go to the first action.
            if let Some(at) = page.keys.cursor
                && !page.keys.drawn.iter().any(|(line, _)| *line == at)
            {
                page.keys.leave();
                page.keys.enter();
            }
        }
        Blocks {
            blocks: blocks.done(),
            starts,
            card_rows,
        }
    }

    // Who made the dark and light themes picked, and their licenses.
    fn theme_credits(&self) -> String {
        let credit = |p: &Palette| {
            format!(
                "{} by {}, {} license",
                p.name,
                short_credit(p.credit),
                p.license
            )
        };
        let (dark, light) = (picked(&self.prefs, true), picked(&self.prefs, false));
        format!("{}. {}", credit(dark), credit(light))
    }

    // Where kennel keeps its settings, tabs and keys, as a path.
    fn folder_description(&self) -> String {
        let folder = tilde(self.kennel.state_dir(), &self.kennel.home);
        format!("Your settings, keys and tabs are saved in {folder}")
    }

    // Found by an account's name too.
    fn account_matches(&self, entry: &Entry, query: &str) -> bool {
        entry.setting == Setting::Accounts
            && (self.kennel.account_rows().iter()).any(|r| r.name.to_lowercase().contains(query))
    }

    fn agent_matches(&self, entry: &Entry, query: &str) -> bool {
        entry.setting == Setting::Agents
            && self.kennel.agents.iter().any(|a| {
                let full = agents::brand(&a.name).map_or("", |b| b.full);
                a.name.to_lowercase().contains(query) || full.to_lowercase().contains(query)
            })
    }

    // The keep-running row says how to quit as kennel runs now, so it is
    // searched by what it says.
    fn quit_hint_matches(&self, entry: &Entry, query: &str) -> bool {
        entry.setting == Setting::KeepRunning && self.how_to_quit().to_lowercase().contains(query)
    }

    fn section_heading(&self, section: Section, first: bool, t: &Tokens) -> AnyElement {
        // Each section heads its part of the page as a title in the
        // primary tone, in line with the words on its card, with a wide gap
        // above it (inside the heading, so one scrolled to the top still has
        // room) marking where the last ended.
        let heading = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S10))
            .px(px(INSET_X))
            .pt(px(if first { S16 } else { S16 + SECTION_GAP }))
            .pb(px(S12))
            .typ(Type::Title)
            .text_color(t.text_primary)
            .child(section.label());
        // The tests read where each title was laid out.
        #[cfg(test)]
        let heading = heading.on_children_prepainted(move |bounds, _, _| {
            if let Some(title) = bounds.first() {
                tests::drew_title(section, title.top());
            }
        });
        heading.into_any_element()
    }

    // The control on the right of a setting's row; `label` is the row's,
    // which names a switch for screen readers.
    fn control(
        &mut self,
        setting: Setting,
        label: &'static str,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let calm = self.calm(cx);
        let knob = |this: &mut Workspace, name: &'static str, on: bool| {
            let at = this.fx.knob(name, on, calm);
            switch(("switch", name_index(name)), label, on, at, true, t)
                .on_click(cx.listener(move |this, _, window, cx| this.flip(name, window, cx)))
                .into_any_element()
        };
        match setting {
            Setting::Mode => {
                let chosen = MODES.iter().position(|(m, _)| *m == self.prefs.theme);
                let slide = self.slide(SlideKey::Mode, chosen, window, cx);
                mode_control(self.prefs.theme, &slide, t, cx)
            }
            Setting::Accent => self.accent_control(window, t, cx),
            Setting::InterfaceSize => self.interface_control(t, cx),
            Setting::FontSize => self.font_control(t, cx),
            Setting::FontFamily => self.font_family_control(t, cx),
            Setting::LineHeight => {
                let now = self.prefs.line_height();
                let chosen = LINE_HEIGHTS.iter().position(|h| *h == now);
                let slide = self.slide(SlideKey::LineHeight, chosen, window, cx);
                segmented(
                    LINE_HEIGHTS.into_iter().enumerate().map(|(i, height)| {
                        segment(
                            ("line-height", i),
                            format!("{height:.1}"),
                            None,
                            height == now,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prefs.line_height = height;
                            this.terminal_changed(cx);
                        }))
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::Cursor => {
                let now = self.prefs.cursor;
                let chosen = CursorChoice::ALL.iter().position(|c| *c == now);
                let slide = self.slide(SlideKey::Cursor, chosen, window, cx);
                segmented(
                    CursorChoice::ALL.map(|cursor| {
                        let color = if cursor == now {
                            t.text_primary
                        } else {
                            t.text_muted
                        };
                        segment(
                            ("cursor", cursor as usize),
                            cursor.label(),
                            Some(cursor_mark(cursor, color)),
                            cursor == now,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prefs.cursor = cursor;
                            this.terminal_changed(cx);
                        }))
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::CursorBlink => {
                let on = self.prefs.cursor_blink;
                knob(self, "cursor-blink", on)
            }
            Setting::Scrollback => {
                let now = self.prefs.scrollback;
                let chosen = SCROLLBACKS.iter().position(|lines| *lines == now);
                let slide = self.slide(SlideKey::Scrollback, chosen, window, cx);
                segmented(
                    SCROLLBACKS.into_iter().enumerate().map(|(i, lines)| {
                        segment(("scrollback", i), lines_label(lines), None, lines == now, t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.prefs.scrollback = lines;
                                this.terminal_changed(cx);
                            }))
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::NewTabsRun => {
                let default = self.default_program();
                let programs = Program::all(&self.kennel.agents);
                if programs.len() > SEGMENTS_MAX {
                    return self.programs_popup(t, cx);
                }
                let chosen = programs.iter().position(|p| *p == default);
                let slide = self.slide(SlideKey::Program, chosen, window, cx);
                self.programs_control(&slide, t, cx)
            }
            Setting::Sidebar => {
                let shown = self.sidebar_mode(window) != SidebarMode::Hidden;
                knob(self, "sidebar", shown)
            }
            Setting::HideAsleep => {
                let on = self.kennel.hide_asleep;
                knob(self, "asleep", on)
            }
            Setting::ConfirmClose => {
                let on = self.prefs.confirm_close;
                knob(self, "confirm", on)
            }
            Setting::KeepRunning => {
                let on = self.prefs.keep_running;
                knob(self, "keep-running", on)
            }
            Setting::Tray => {
                let on = self.prefs.tray;
                knob(self, "tray", on)
            }
            Setting::Notify => {
                let on = self.prefs.notify;
                knob(self, "notify", on)
            }
            Setting::Sound => {
                let on = self.prefs.sound;
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S12))
                    .child(sound_buttons(t))
                    .child(knob(self, "sound", on))
                    .into_any_element()
            }
            Setting::Badge => {
                let on = self.prefs.badge;
                knob(self, "badge", on)
            }
            Setting::Mini => {
                let on = self.mini.is_some();
                knob(self, "mini", on)
            }
            Setting::RemindAfter => {
                let choices = std::iter::once(None).chain(prefs::REMIND_AFTER.map(Some));
                let now = self.prefs.remind_after_min;
                let chosen = choices.clone().position(|after| after == now);
                let slide = self.slide(SlideKey::RemindAfter, chosen, window, cx);
                segmented(
                    choices.enumerate().map(|(i, after)| {
                        let label = match after {
                            Some(minutes) => format!("{minutes}m"),
                            None => "Off".into(),
                        };
                        segment(("remind-after", i), label, None, after == now, t).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.prefs.remind_after_min = after;
                                this.save_prefs();
                                this.sync_nudges(cx);
                                cx.notify();
                            }),
                        )
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::ClaudeUsage => {
                let on = self.prefs.claude_usage;
                knob(self, "claude-usage", on)
            }
            Setting::AutoContinue => {
                let on = self.prefs.auto_continue;
                knob(self, "auto-continue", on)
            }
            Setting::KeepAwake => {
                let on = self.prefs.keep_awake;
                knob(self, "keep-awake", on)
            }
            Setting::SleepTight => {
                let on = self.prefs.sleep_tight;
                knob(self, "sleep-tight", on)
            }
            Setting::KeepScreens => {
                let on = self.prefs.keep_screens;
                knob(self, "keep-screens", on)
            }
            Setting::PlainClick => {
                let on = self.prefs.plain_click;
                knob(self, "plain-click", on)
            }
            Setting::ProgramCopy => {
                let on = self.prefs.program_copy;
                knob(self, "program-copy", on)
            }
            Setting::ResumePrograms => {
                let on = self.prefs.resume_programs;
                knob(self, "resume-programs", on)
            }
            Setting::OptionAsMeta => {
                let now = self.prefs.option_as_meta;
                let chosen = OptionAsMeta::ALL.iter().position(|o| *o == now);
                let slide = self.slide(SlideKey::OptionAsMeta, chosen, window, cx);
                segmented(
                    OptionAsMeta::ALL.map(|option| {
                        segment(
                            ("option-as-meta", option as usize),
                            option.label(),
                            None,
                            option == self.prefs.option_as_meta,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prefs.option_as_meta = option;
                            cx.set_global(option);
                            this.save_prefs();
                            cx.notify();
                        }))
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::SleepIdle => {
                let now = self.prefs.sleep_idle;
                let chosen = SleepAfter::ALL.iter().position(|a| *a == now);
                let slide = self.slide(SlideKey::SleepIdle, chosen, window, cx);
                segmented(
                    SleepAfter::ALL.map(|after| {
                        segment(
                            ("sleep-idle", after as usize),
                            after.label(),
                            None,
                            after == self.prefs.sleep_idle,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prefs.sleep_idle = after;
                            this.save_prefs();
                            this.sync_meter(cx);
                            cx.notify();
                        }))
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::Runaway => {
                let now = self.prefs.runaway;
                let chosen = RunawayAt::ALL.iter().position(|a| *a == now);
                let slide = self.slide(SlideKey::Runaway, chosen, window, cx);
                segmented(
                    RunawayAt::ALL.map(|at| {
                        segment(
                            ("runaway", at as usize),
                            at.label(),
                            None,
                            at == self.prefs.runaway,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prefs.runaway = at;
                            this.save_prefs();
                            this.runaway_limit_changed(cx);
                        }))
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::AwayBrake => {
                let now = self.prefs.away_brake;
                let chosen = std::iter::once(None)
                    .chain(brake::AWAY_CHOICES.map(Some))
                    .position(|at| at == now);
                let slide = self.slide(SlideKey::AwayBrake, chosen, window, cx);
                segmented(
                    std::iter::once(None)
                        .chain(brake::AWAY_CHOICES.map(Some))
                        .enumerate()
                        .map(|(i, at)| {
                            let label = match at {
                                Some(at) => format!("{at}%"),
                                None => "Off".into(),
                            };
                            segment(
                                ("away-brake", i),
                                label,
                                None,
                                at == self.prefs.away_brake,
                                t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.prefs.away_brake = at;
                                    this.save_prefs();
                                    this.check_brakes(cx);
                                    cx.notify();
                                },
                            ))
                        }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::Reserve => {
                let now = self.prefs.reserve;
                let chosen = std::iter::once(None)
                    .chain(brake::RESERVE_CHOICES.map(Some))
                    .position(|keep| keep == now);
                let slide = self.slide(SlideKey::Reserve, chosen, window, cx);
                segmented(
                    std::iter::once(None)
                        .chain(brake::RESERVE_CHOICES.map(Some))
                        .enumerate()
                        .map(|(i, keep)| {
                            let label = match keep {
                                Some(keep) => format!("{keep}%"),
                                None => "Off".into(),
                            };
                            segment(("reserve", i), label, None, keep == self.prefs.reserve, t)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    // Off or changed, what the old one stopped
                                    // is let go; a new one trips afresh.
                                    if this.prefs.reserve != keep {
                                        this.brake_release(brake::Why::Reserve);
                                    }
                                    this.prefs.reserve = keep;
                                    this.save_prefs();
                                    this.check_brakes(cx);
                                    this.watch_usage(cx);
                                    cx.notify();
                                }))
                        }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::LoopStop => {
                let on = self.prefs.loop_stop;
                knob(self, "loop-stop", on)
            }
            Setting::AwayAfter => {
                let now = self.prefs.away_after;
                let chosen = prefs::AWAY_AFTER.iter().position(|m| *m == now);
                let slide = self.slide(SlideKey::AwayAfter, chosen, window, cx);
                segmented(
                    prefs::AWAY_AFTER.map(|minutes| {
                        let label = match minutes {
                            60 => "1h".to_string(),
                            m if m % 60 == 0 => format!("{}h", m / 60),
                            m => format!("{m}m"),
                        };
                        segment(
                            ("away-after", minutes as usize),
                            label,
                            None,
                            minutes == self.prefs.away_after,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prefs.away_after = minutes;
                            this.save_prefs();
                            cx.notify();
                        }))
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::GettingStarted => {
                let on = self.prefs.onboarding.list == ListState::Showing;
                knob(self, "getting-started", on)
            }
            Setting::Tips => {
                let on = self.prefs.onboarding.tips;
                knob(self, "tips", on)
            }
            Setting::PickUp => {
                let on = self.prefs.pick_up;
                knob(self, "pick-up", on)
            }
            Setting::Elsewhere => {
                let on = self.prefs.elsewhere;
                knob(self, "elsewhere", on)
            }
            Setting::RowChanges => {
                let on = self.prefs.row_changes;
                knob(self, "changes", on)
            }
            Setting::TwoLineRows => {
                let on = self.prefs.two_line_rows;
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S12))
                    .child(row_preview(on, t))
                    .child(knob(self, "two-line-rows", on))
                    .into_any_element()
            }
            Setting::Editor => self.editor_control(window, t, cx),
            Setting::Undo => {
                let on = self.prefs.undo;
                knob(self, "undo", on)
            }
            Setting::UndoCap => {
                let now = self.prefs.undo_cap;
                let chosen = UndoCap::ALL.iter().position(|c| *c == now);
                let slide = self.slide(SlideKey::UndoCap, chosen, window, cx);
                segmented(
                    UndoCap::ALL.map(|cap| {
                        segment(
                            ("undo-cap", cap as usize),
                            cap.label(),
                            None,
                            cap == self.prefs.undo_cap,
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prefs.undo_cap = cap;
                            this.save_prefs();
                            cx.notify();
                        }))
                    }),
                    &slide,
                    t,
                )
                .into_any_element()
            }
            Setting::UndoExclude => self.exclude_control(window, t, cx),
            Setting::Prompts => self.add_prompt_control(t, cx),
            Setting::UndoCovers => self.clear_copies_control(t, cx),
            Setting::Footprint => self.footprint_control(t, cx),
            // A version is read, not typed: the interface's figures.
            Setting::Version => div()
                .typ(Type::Body)
                .tabular_nums()
                .text_color(t.text_secondary)
                .child(env!("CARGO_PKG_VERSION"))
                .into_any_element(),
            Setting::Folder => {
                let folder = self.kennel.state_dir().to_path_buf();
                let label = platform::show_folder(platform::SYSTEM).unwrap_or("Open Folder");
                button_sized("settings-folder", label, Kind::Secondary, Size::Md, t)
                    .on_click(move |_, _, cx| cx.open_with_system(&folder))
                    .into_any_element()
            }
            Setting::DarkThemes
            | Setting::LightThemes
            | Setting::Agents
            | Setting::Accounts
            | Setting::Keys
            | Setting::Sets
            | Setting::Themes => div().into_any_element(),
        }
    }

    // Each project set with its tabs and where it was saved from, and a
    // button to rename it and one to delete it, which asks first. Changes
    // go to sets.json at once (Kennel::rename_set, delete_set).
    fn set_rows(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
        let home = &self.kennel.home;
        if self.kennel.sets.is_empty() {
            return vec![item_none(
                "No sets yet. A folder's menu saves its tabs as one.",
                t,
            )];
        }
        self.kennel
            .sets
            .iter()
            .enumerate()
            .map(|(i, set)| {
                let name = set.name.clone();
                let rename = format!("Rename {name}");
                let delete = format!("Delete {name}");
                let renamed = name.clone();
                let rename = icon_button(("set-rename", i), assets::PENCIL, &rename, t)
                    .tooltip(tooltip(rename, None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_rename_set(renamed.clone(), window, cx)
                    }));
                let delete = icon_button(("set-delete", i), assets::TRASH, &delete, t)
                    .tooltip(tooltip(delete, None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_delete_set(name.clone(), window, cx)
                    }));
                // How many tabs in words, then where it was saved from as
                // a path.
                let tabs = super::sets::tab_count(set);
                let detail = div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(S6))
                    .child(item_detail(tabs, false, t).flex_none())
                    .children(sets::root_dir(set, home).map(|root| {
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(S6))
                            .child(item_detail("·", false, t).flex_none())
                            .child(item_detail(tilde(&root, home), true, t))
                    }));
                item_row(("set-row", i), set.name.clone(), false, t)
                    .child(item_words(
                        set.name.clone(),
                        Some(detail.into_any_element()),
                        t,
                    ))
                    .child(rename)
                    .child(delete)
                    .into_any_element()
            })
            .collect()
    }

    // The theme's own accent, then six of the theme's own colors. In system
    // mode the first is half the dark pick's, half the light pick's, since
    // it follows the desktop from one to the other.
    fn accent_control(
        &self,
        window: &Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let palette = theme::resolve(&self.prefs, window.appearance());
        let chosen = self.prefs.accent;
        // The chosen swatch's ring; under the pointer, the others show it
        // faintly, so a click's result shows before it.
        let ring = |group: &'static str, on: bool| {
            // Its old 4 px gap: hugging the swatch, the accent ring would run into
            // the chosen swatch's own accent fill.
            let ring = focus_ring_at(SWATCH / 2., S4, t.focus_ring).id("ring");
            if on {
                ring
            } else {
                ring.opacity(0.).group_hover(group, |s| s.opacity(0.5))
            }
        };
        let edge = |el: Div| {
            el.shadow(vec![BoxShadow {
                color: t.border,
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(1.),
                inset: true,
            }])
        };
        let dot = |color: Hsla| div().size(px(SWATCH)).rounded_full().bg(color);
        let split = self.prefs.theme == ThemeChoice::System;
        let own_accent = |dark: bool| theme::derived(picked(&self.prefs, dark).id).accent;
        // A corner radius can't pass half a side, so the left half is a whole
        // circle cut down the middle.
        let own = div()
            .id("accent-theme")
            .group("accent-theme")
            .relative()
            .size(px(SWATCH))
            .when(split, |el| {
                el.child(dot(own_accent(false))).child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(SWATCH / 2.))
                        .h_full()
                        .overflow_hidden()
                        .child(dot(own_accent(true))),
                )
            })
            .when(!split, |el| {
                el.child(dot(theme::derived(palette.id).accent))
            })
            .child(edge(div().absolute().inset_0().rounded_full()))
            .child(ring("accent-theme", chosen.is_none()))
            .tooltip(tooltip("The theme's own", None))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                this.prefs.accent = None;
                this.apply_theme(window, cx);
            }));
        let colors = AccentChoice::ALL.map(|choice| {
            let color = super::color::hex(palette.term.ansi[choice.ansi()]);
            let group = ACCENT_GROUPS[choice as usize];
            div()
                .id(("accent", choice as usize))
                .group(group)
                .relative()
                .size(px(SWATCH))
                .child(edge(div().size_full().rounded_full().bg(color)))
                .child(ring(group, chosen == Some(choice)))
                .tooltip(tooltip(choice.label(), None))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.prefs.accent = Some(choice);
                    this.apply_theme(window, cx);
                }))
        });
        div()
            .flex()
            .items_center()
            .gap(px(SWATCH_GAP))
            .pr(px(S4))
            .child(own)
            .children(colors)
            .into_any_element()
    }

    // One step of a stepper, and whether it moved: at either end it stops
    // repeating.
    fn stepper_step(&mut self, what: Stepper, by: i32, cx: &mut Context<Workspace>) -> bool {
        match what {
            Stepper::Font => {
                let before = self.prefs.font_size();
                self.set_font_size(before + by as f32, cx);
                self.prefs.font_size() != before
            }
            Stepper::Interface => self.step_interface(by, cx),
        }
    }

    // A stepper pressed: one step at once, and more while it is held.
    fn hold_step(&mut self, what: Stepper, by: i32, cx: &mut Context<Workspace>) {
        self.stepper_step(what, by, cx);
        let repeat = cx.spawn(async move |this, cx| {
            let mut wait = REPEAT_AFTER;
            loop {
                cx.background_executor().timer(wait).await;
                let stepped = this.update(cx, |this, cx| this.stepper_step(what, by, cx));
                if !matches!(stepped, Ok(true)) {
                    break;
                }
                wait = REPEAT_EVERY;
            }
        });
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.repeat = Some(repeat);
        }
    }

    // Let go, on the stepper or anywhere else: no more steps.
    fn release_step(&mut self) {
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.repeat = None;
        }
    }

    // The terminal font a step at a time; the keys do the same from
    // anywhere.
    fn font_control(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let size = self.prefs.font_size();
        let ends = (size > FONT_MIN, size < FONT_MAX);
        self.stepper(Stepper::Font, format!("{size} px"), ends, t, cx)
    }

    // The whole interface a step at a time, like the font.
    fn interface_control(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let size = self.prefs.interface_size();
        let ends = (
            size > INTERFACE_SIZES[0],
            size < INTERFACE_SIZES[INTERFACE_SIZES.len() - 1],
        );
        self.stepper(Stepper::Interface, format!("{size}%"), ends, t, cx)
    }

    // A terminal setting changed: every terminal takes it at once, and the
    // still screens of sleeping tabs with them.
    fn terminal_changed(&mut self, cx: &mut Context<Workspace>) {
        self.restyle_terminals(cx);
        self.save_prefs();
        cx.notify();
    }

    // Default, which is kennel's own pick, then each monospace family
    // installed, and which of them is in use. One you chose that no longer
    // is installed reads as default, and stays in the file for when it is
    // again.
    fn font_choices(&self) -> (Vec<String>, usize) {
        let wanted = self.prefs.font_family.trim().to_string();
        let families = terminal::monospace_families(&wanted);
        let now = families
            .iter()
            .position(|f| *f == wanted)
            .map_or(0, |i| i + 1);
        let choices = std::iter::once(String::new()).chain(families).collect();
        (choices, now)
    }

    // A pop-up button with the font in use, since a computer can have more
    // monospace fonts than a row of segments holds. Its list opens on the
    // press, on the font in use; the pointer or the arrow keys light a
    // line, and a click or enter uses it.
    fn font_family_control(&mut self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let (choices, now) = self.font_choices();
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return div().into_any_element();
        };
        let mine = page.popup_list == PopupList::Font;
        let lit = page.popup.filter(|_| mine);
        page.popup_drawn |= mine;
        let scroll = page.popup_scroll.clone();
        let button = popup_button(
            "font-family",
            "Font",
            family_label(&choices[now]),
            lit.is_some(),
            W_POPUP,
            t,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| this.press_popup(now, window, cx)),
        )
        // Space or enter on the button, which press on letting go: they
        // open the list, and with it open use the lit line, as on a menu.
        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
            if e.is_keyboard() && !this.popup_enter(window, cx) {
                this.open_popup(now, cx);
            }
        }));
        let list = lit.map(|lit| {
            let lines = choices.iter().enumerate().map(|(i, family)| {
                popup_line(
                    ("font-family-line", i),
                    family_label(family),
                    i == now,
                    i == lit,
                    t,
                )
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if let Some(Overlay::Settings(page)) = &mut this.overlay
                        && page.popup.is_some_and(|at| at != i)
                    {
                        page.popup = Some(i);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.popup_pick(i, window, cx)))
            });
            // Under the button, its right edge on the button's, and moved
            // up to stay in the window near its foot.
            div().absolute().top(px(H_CTRL_MD + S4)).right_0().child(
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .snap_to_window_with_margin(px(S8))
                        .child(
                            popup_list("font-family-list", "Font", W_POPUP, &scroll, t)
                                .children(lines),
                        ),
                )
                .with_priority(1),
            )
        });
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(list)
            .into_any_element()
    }

    // The add button's list under Agents, for the demo steps.
    #[cfg(debug_assertions)]
    pub(super) fn open_agent_list(&mut self, cx: &mut Context<Workspace>) {
        self.open_list(PopupList::Agents, 0, cx);
    }

    // "New tabs run"'s list, on the program in use, for the demo steps.
    // Drawn only with an agent of your own beside Claude, Codex and a shell.
    #[cfg(debug_assertions)]
    pub(super) fn open_programs_list(&mut self, cx: &mut Context<Workspace>) {
        let default = self.default_program();
        let now = Program::all(&self.kennel.agents)
            .iter()
            .position(|p| *p == default)
            .unwrap_or(0);
        self.open_list(PopupList::Programs, now, cx);
    }

    // Where the font in use is in its list, for the demo steps.
    #[cfg(debug_assertions)]
    pub(super) fn font_in_use(&self) -> usize {
        self.font_choices().1
    }

    // A press on the font's button: its list opens, and the pane takes the
    // keys from wherever they were (a field would take the arrows for its
    // caret), with the theme cards and the list of keys letting go of them.
    pub(super) fn press_popup(
        &mut self,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.press_list(PopupList::Font, at, window, cx);
    }

    fn press_list(
        &mut self,
        list: PopupList,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.cursor = None;
            page.keys.leave();
            let pane = page.gallery.clone();
            window.focus(&pane, cx);
        }
        self.open_list(list, at, cx);
    }

    // The font's list, open with line `at` lit.
    pub(super) fn open_popup(&mut self, at: usize, cx: &mut Context<Workspace>) {
        self.open_list(PopupList::Font, at, cx);
    }

    fn open_list(&mut self, list: PopupList, at: usize, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.popup = Some(at);
            page.popup_list = list;
            page.popup_scroll.scroll_to_item(at);
            cx.notify();
        }
    }

    // Closes the list, and whether it was open.
    pub(super) fn close_popup(&mut self, cx: &mut Context<Workspace>) -> bool {
        match &mut self.overlay {
            Some(Overlay::Settings(page)) if page.popup.is_some() => {
                page.popup = None;
                cx.notify();
                true
            }
            _ => false,
        }
    }

    // Up or down in the open list, and whether it was open to take them.
    pub(super) fn popup_step(&mut self, by: isize, cx: &mut Context<Workspace>) -> bool {
        let lines = match &self.overlay {
            Some(Overlay::Settings(page)) => match page.popup_list {
                PopupList::Agents => self.agent_choices().len(),
                PopupList::Programs => Program::all(&self.kennel.agents).len(),
                PopupList::Font => self.font_choices().0.len(),
            },
            _ => 0,
        };
        let last = lines.saturating_sub(1);
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return false;
        };
        let Some(at) = page.popup else {
            return false;
        };
        let next = (at as isize + by).clamp(0, last as isize) as usize;
        page.popup = Some(next);
        page.popup_scroll.scroll_to_item(next);
        cx.notify();
        true
    }

    // The lit line's font, in use and saved, its agent added, or its program
    // used for new tabs, and the list closed.
    pub(super) fn popup_pick(
        &mut self,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let list = match &self.overlay {
            Some(Overlay::Settings(page)) => page.popup_list,
            _ => PopupList::Font,
        };
        self.close_popup(cx);
        if list == PopupList::Programs {
            if let Some(program) = Program::all(&self.kennel.agents).get(at) {
                self.pick_program(program, cx);
            }
            return;
        }
        if list == PopupList::Agents {
            match self.agent_choices().get(at).cloned() {
                Some(Some(preset)) => self.add_agent(preset, cx),
                Some(None) => self.open_agent_form(window, cx),
                None => {}
            }
            return;
        }
        let Some(family) = self.font_choices().0.get(at).cloned() else {
            return;
        };
        self.prefs.font_family = family.clone();
        terminal::set_family(&family);
        self.terminal_changed(cx);
        // Paths and keys in the interface are set in it too, and the
        // components' own monospace text.
        theme::push_mono(cx);
        cx.refresh_windows();
    }

    // Whether the keys are on the pane itself rather than a control in it.
    fn settings_pane_focused(&self, window: &Window) -> bool {
        matches!(&self.overlay, Some(Overlay::Settings(page)) if page.gallery.is_focused(window))
    }

    // Enter while the list is open, and whether it was.
    fn popup_enter(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> bool {
        let lit = match &self.overlay {
            Some(Overlay::Settings(page)) => page.popup,
            _ => None,
        };
        match lit {
            Some(at) => {
                self.popup_pick(at, window, cx);
                true
            }
            None => false,
        }
    }

    // Minus, the value and plus in one well like a segmented control,
    // `ends` saying whether each way has a step left. A button steps as it
    // is pressed and keeps stepping while held.
    fn stepper(
        &self,
        what: Stepper,
        value: String,
        (smaller, bigger): (bool, bool),
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let button = |id: (&'static str, usize), path: SharedString, by: i32, enabled: bool| {
            let label = if by < 0 { "Smaller" } else { "Bigger" };
            step_button(id, path, label, enabled, t)
                // The pointer steps on the press; enter and space, which
                // press on letting go, take one step each.
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    if e.is_keyboard() {
                        this.stepper_step(what, by, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.hold_step(what, by, cx)),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.release_step()),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.release_step()),
                )
        };
        let id = what as usize;
        let smaller = button(("step-smaller", id), assets::MINUS.into(), -1, smaller);
        let bigger = button(("step-bigger", id), IconName::Plus.path(), 1, bigger);
        track_well(div().flex().flex_none().items_center(), t)
            .h(px(H_SEGMENTED))
            .child(smaller)
            .child(
                div()
                    .w(px(READOUT))
                    .flex()
                    .justify_center()
                    .typ(Type::Body)
                    .tabular_nums()
                    .text_color(t.text_primary)
                    .child(value),
            )
            .child(bigger)
            .into_any_element()
    }

    fn programs_control(
        &self,
        slide: &Slide,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let default = self.default_program();
        let agents = &self.kennel.agents;
        let programs: Vec<Stateful<Div>> = Program::all(agents)
            .into_iter()
            .enumerate()
            .map(|(i, program)| {
                let chosen = program == default;
                let color = if chosen { t.text_primary } else { t.text_muted };
                let mark = marks::program(&program, agents, color, t).into_any_element();
                let label = self.program_label(&program);
                segment(("program", i), label, Some(mark), chosen, t)
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_program(&program, cx)))
            })
            .collect();
        segmented(programs, slide, t).into_any_element()
    }

    // The short name of what a new tab runs, as its vendor writes it; a
    // name you gave an agent stays as you wrote it.
    fn program_label(&self, program: &Program) -> String {
        match program {
            Program::Builtin(provider) => provider.name(),
            Program::Agent(name) => agents::brand(name).map_or(name.as_str(), |b| b.short),
        }
        .to_string()
    }

    // Uses a program for new tabs, and saves it.
    fn pick_program(&mut self, program: &Program, cx: &mut Context<Workspace>) {
        match program {
            Program::Builtin(provider) => {
                self.prefs.provider = *provider;
                self.prefs.agent = None;
            }
            Program::Agent(name) => self.prefs.agent = Some(name.clone()),
        }
        self.save_prefs();
        cx.notify();
    }

    // "New tabs run" past SEGMENTS_MAX choices: a pop-up button like the
    // font's, naming the one in use, whose list has each program's mark
    // after the check slot, as the new tab dialog shows them.
    fn programs_popup(&mut self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let default = self.default_program();
        let programs = Program::all(&self.kennel.agents);
        let now = programs.iter().position(|p| *p == default).unwrap_or(0);
        let labels: Vec<String> = programs.iter().map(|p| self.program_label(p)).collect();
        let marks: Vec<AnyElement> = programs
            .iter()
            .map(|p| marks::program(p, &self.kennel.agents, popup_ink(t), t).into_any_element())
            .collect();
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return div().into_any_element();
        };
        let mine = page.popup_list == PopupList::Programs;
        let lit = page.popup.filter(|_| mine);
        page.popup_drawn |= mine;
        let scroll = page.popup_scroll.clone();
        let button = popup_button(
            "programs",
            "New tabs run",
            labels[now].clone(),
            lit.is_some(),
            W_POPUP,
            t,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.press_list(PopupList::Programs, now, window, cx)
            }),
        )
        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
            if e.is_keyboard() && !this.popup_enter(window, cx) {
                this.open_list(PopupList::Programs, now, cx);
            }
        }));
        let list = lit.map(|lit| {
            let lines = labels
                .into_iter()
                .zip(marks)
                .enumerate()
                .map(|(i, (label, mark))| {
                    let chosen = i == now;
                    let check = div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .w(px(ICON_SM))
                        .when(chosen, |el| {
                            el.child(icon("icons/check.svg", ICON_SM, popup_ink(t)))
                        });
                    let lead = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S6))
                        .child(check)
                        .child(mark);
                    popup_line_led(("programs-line", i), label, chosen, i == lit, lead, t)
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if let Some(Overlay::Settings(page)) = &mut this.overlay
                                && page.popup.is_some_and(|at| at != i)
                            {
                                page.popup = Some(i);
                                cx.notify();
                            }
                        }))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.popup_pick(i, window, cx)),
                        )
                });
            div().absolute().top(px(H_CTRL_MD + S4)).right_0().child(
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .snap_to_window_with_margin(px(S8))
                        .child(
                            popup_list("programs-list", "New tabs run", W_POPUP, &scroll, t)
                                .children(lines),
                        ),
                )
                .with_priority(1),
            )
        });
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(list)
            .into_any_element()
    }

    // A gallery's heading, drawn like a setting's row since the galleries are
    // the page's main settings: "dark theme", the theme picked for it under
    // that, and for the side not in use, when it is.
    fn gallery_header(
        &self,
        entry: &Entry,
        dark: bool,
        dark_now: bool,
        first: bool,
        actions: AnyElement,
        t: &Tokens,
    ) -> Div {
        // The card under the pointer, else the one picked: its name, and
        // for the side not in use, when that is. Who made it is the card's
        // tooltip, and About's.
        let hovered = match &self.overlay {
            Some(Overlay::Settings(page)) => page.hovered.and_then(palettes::by_id),
            _ => None,
        };
        let shown = hovered
            .filter(|p| p.dark == dark)
            .unwrap_or_else(|| picked(&self.prefs, dark));
        let mut description = shown.name.to_string();
        if dark != dark_now {
            if self.prefs.theme == ThemeChoice::System {
                description += &format!(" · used when your desktop is {}", side(dark));
            } else {
                description += &format!(" · used in {} mode", side(dark));
            }
        }
        // Off the cards, in line with the words on them, with room from the
        // gallery above it rather than a line. The words keep to one line,
        // cut short if they must: what the pointer is over changes them, and
        // a heading that grew a line would move the cards under the pointer.
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(S2))
            .child(
                div()
                    .typ(Type::Body)
                    .text_color(t.text_primary)
                    .child(entry.label),
            )
            .child(
                div()
                    .typ(Type::Prose)
                    .text_color(t.text_muted)
                    .truncate()
                    .child(description),
            );
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S24))
            .min_h(px(H_SETTING_ROW))
            .py(px(S12))
            .px(px(INSET_X))
            .when(!first, |el| el.mt(px(S8)))
            .child(words)
            .child(actions)
    }

    #[allow(clippy::too_many_arguments)]
    fn card_row(
        &self,
        cards: &[&'static Palette],
        columns: usize,
        gallery_focused: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return div();
        };
        let cursor = page.cursor.filter(|_| gallery_focused);
        div()
            .flex()
            .flex_none()
            .gap(px(S12))
            // Room for the rings, which sit up to 8 px outside the cards,
            // inside the row: a row scrolled into sight shows its rings
            // whole. The margins take the room back, so the cards still line
            // up with the rows above and sit 12 apart. No negative margin
            // above a row: one collapsed the row's height in the layout, so
            // every row after the first was drawn over the heading below.
            .mx(px(-S8))
            .p(px(S8))
            .children(cards.iter().map(|&p| {
                let id = p.id;
                let chosen = picked(&self.prefs, p.dark).id == id;
                let preview = page.preview(p);
                let card = theme_card(p, preview, chosen, cursor == Some(p.id), t);
                card.on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if let Some(Overlay::Settings(page)) = &mut this.overlay {
                        let was = page.hovered;
                        match (*over, page.hovered == Some(id)) {
                            (true, _) => page.hovered = Some(id),
                            (false, true) => page.hovered = None,
                            (false, false) => {}
                        }
                        if page.hovered != was {
                            cx.notify();
                        }
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(Overlay::Settings(page)) = &mut this.overlay {
                        page.cursor = Some(id);
                        page.keys.leave();
                        let gallery = page.gallery.clone();
                        window.focus(&gallery, cx);
                    }
                    this.pick_theme(id, window, cx);
                }))
            }))
            // Gaps in a short last row, as wide as a card with its padding,
            // so the cards there are no wider than the rest.
            .children((cards.len()..columns).map(|_| div().flex_1().min_w_0().p(px(S4))))
    }

    // Your agents, each with a remove button, then the presets not added
    // yet and a way to add your own. Changes save to agents.json at once.
    fn agent_rows(&mut self, t: &Tokens, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
        let agents = &self.kennel.agents;
        let mut rows: Vec<AnyElement> = agents
            .iter()
            .enumerate()
            .map(|(i, agent)| {
                let name = agent.name.clone();
                // A preset still under its key reads as its vendor writes it.
                let shown = agents::brand(&name).map_or(name.clone(), |b| b.full.into());
                let what = format!("Remove {shown}");
                let remove = icon_button(("agent-remove", i), IconName::Close.path(), &what, t)
                    .tooltip(tooltip(what, None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_agent(&name, cx)));
                // The lines that run: by id, where the agent takes one.
                let (command, resume) = match (&agent.command_with_id, &agent.resume_with_id) {
                    (Some(command), Some(resume)) => (command, Some(resume)),
                    _ => (&agent.command, agent.resume.as_ref()),
                };
                let commands = match resume {
                    Some(resume) => format!("{command}  ·  {resume}"),
                    None => command.clone(),
                };
                let program = Program::Agent(agent.name.clone());
                item_row(("agent-row", i), shown.clone(), i == 0, t)
                    .child(mark_tile(
                        marks::program(&program, agents, t.text_secondary, t),
                        t,
                    ))
                    .child(item_words(
                        shown,
                        Some(item_detail(commands, true, t).into_any_element()),
                        t,
                    ))
                    .child(remove)
                    .into_any_element()
            })
            .collect();
        // One button adds the rest: the presets not added yet and your own
        // command, in a list like the font's, so the card is your agents
        // and no wall of choices.
        let none = agents.is_empty();
        let label = if none { "Add an agent" } else { "Add another" };
        let choices = self.agent_choices();
        let add = self.agent_add_control(&choices, t, cx);
        rows.push(
            item_row("agent-add-row", label, none, t)
                .child(mark_tile(icon("icons/plus.svg", ICON, t.text_secondary), t))
                .child(
                    setting_words(
                        label,
                        "A preset, or any CLI as your own command. Saved in agents.json, \
                         beside your settings."
                            .into(),
                        t,
                    )
                    .flex_1()
                    .pr(px(S12)),
                )
                .child(add)
                .into_any_element(),
        );
        rows
    }

    // What the add button's list offers: each preset not added yet, then
    // your own command (None).
    pub(super) fn agent_choices(&self) -> Vec<Option<Agent>> {
        agents::presets()
            .into_iter()
            .filter(|p| self.kennel.agent(&p.name).is_none())
            .map(Some)
            .chain(std::iter::once(None))
            .collect()
    }

    // "Add…" and, while it is open, its list under it.
    fn agent_add_control(
        &mut self,
        choices: &[Option<Agent>],
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let Some(Overlay::Settings(page)) = &mut self.overlay else {
            return div().into_any_element();
        };
        let mine = page.popup_list == PopupList::Agents;
        let lit = page.popup.filter(|_| mine);
        page.popup_drawn |= mine;
        let scroll = page.popup_scroll.clone();
        let button = button_sized("agent-add", "Add Agent…", Kind::Secondary, Size::Md, t)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.press_list(PopupList::Agents, 0, window, cx)
                }),
            )
            .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
                if e.is_keyboard() && !this.popup_enter(window, cx) {
                    this.open_list(PopupList::Agents, 0, cx);
                }
            }));
        let list = lit.map(|lit| {
            let lines = choices.iter().enumerate().map(|(i, choice)| {
                // Each preset leads with its mark, as its row will once
                // added, and your own command with the plus.
                let ink = popup_ink(t);
                let (name, lead) = match choice {
                    Some(preset) => (
                        agents::brand(&preset.name)
                            .map_or(preset.name.as_str(), |b| b.full)
                            .to_string(),
                        marks::program(
                            &Program::Agent(preset.name.clone()),
                            std::slice::from_ref(preset),
                            ink,
                            t,
                        ),
                    ),
                    None => (
                        "Your Own Command…".to_string(),
                        div()
                            .flex()
                            .flex_none()
                            .justify_center()
                            .w(px(ICON))
                            .child(icon(IconName::Plus.path(), ICON_SM, ink)),
                    ),
                };
                popup_line_led(("agent-add-line", i), name, false, i == lit, lead, t)
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if let Some(Overlay::Settings(page)) = &mut this.overlay
                            && page.popup.is_some_and(|at| at != i)
                        {
                            page.popup = Some(i);
                            cx.notify();
                        }
                    }))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.popup_pick(i, window, cx)),
                    )
            });
            div().absolute().top(px(H_CTRL_MD + S4)).right_0().child(
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .snap_to_window_with_margin(px(S8))
                        .child(
                            popup_list("agent-add-list", "Agents", W_POPUP, &scroll, t)
                                .children(lines),
                        ),
                )
                .with_priority(1),
            )
        });
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(list)
            .into_any_element()
    }

    // Picks up hand edits to agents.json wherever agents are picked from.
    pub(super) fn reload_agents(&mut self, cx: &mut Context<Workspace>) {
        if let Some(warning) = self.kennel.reload_agents() {
            self.toast(warning, true, cx);
        }
        self.welcome.recheck();
    }

    pub(super) fn add_agent(&mut self, agent: Agent, cx: &mut Context<Workspace>) {
        let name = agents::brand(&agent.name).map_or(agent.name.clone(), |b| b.short.into());
        match self.kennel.add_agent(agent) {
            Ok(()) => self.done(format!("Added {name}"), cx),
            Err(err) => self.toast(err, true, cx),
        }
        self.welcome.recheck();
        cx.notify();
    }

    fn remove_agent(&mut self, name: &str, cx: &mut Context<Workspace>) {
        if let Err(err) = self.kennel.remove_agent(name) {
            self.toast(err, true, cx);
            cx.notify();
            return;
        }
        if self.prefs.agent.as_deref() == Some(name) {
            self.prefs.agent = None;
            self.save_prefs();
        }
        self.welcome.recheck();
        cx.notify();
    }
}

impl SettingsPage {
    // Scrolls the card row the cursor is on into sight.
    fn reveal_cursor(&self) {
        let row = self
            .card_rows
            .iter()
            .find(|(id, _)| Some(*id) == self.cursor)
            .map(|(_, row)| *row);
        if let Some(row) = row {
            self.scroll.scroll_to_item(row);
        }
    }
}

fn side(dark: bool) -> &'static str {
    if dark { "dark" } else { "light" }
}

// What the plain click setting does, with the click that still opens links
// while it is off, as this system writes it.
fn plain_click_description() -> String {
    format!(
        "Links, files at a line and images, in an agent's tab too. Off, only {} does.",
        crate::terminal::link_click(platform::SYSTEM)
    )
}

// A font as its pop-up button and list name it: none is kennel's own.
fn family_label(family: &str) -> String {
    if family.is_empty() {
        "Default".to_string()
    } else {
        family.to_string()
    }
}

fn font_family_description() -> String {
    format!(
        "The monospace fonts on this computer. Default is {}, Kennel's pick.",
        terminal::own_family()
    )
}

// A count of lines as the settings write it: 10,000.
fn lines_label(lines: u32) -> String {
    let digits = lines.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// Element ids for the switches, by their names.
fn name_index(name: &str) -> usize {
    SWITCHES
        .iter()
        .position(|n| *n == name)
        .unwrap_or(usize::MAX)
}

// Lets you hear the two sounds, even with the switch off, so you know them
// before turning them on. They play whatever the system says about
// disturbing, as you asked for them.
fn sound_buttons(t: &Tokens) -> Div {
    let part = |id: &'static str, label: &'static str, text: &'static str, chime| {
        group_part(id, label, text, t)
            .tooltip(tooltip(label, None))
            .tooltip_show_delay(tooltip_delay())
            .on_click(move |_, _, _| platform::alert::play(chime))
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S8))
        .child(
            div()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("Play"),
        )
        .child(button_group(
            [
                part(
                    "sound-play-done",
                    "Play the “Done” sound",
                    "Done",
                    platform::Chime::Done,
                ),
                part(
                    "sound-play-needs-you",
                    "Play the “Needs You” sound",
                    "Needs You",
                    platform::Chime::NeedsYou,
                ),
            ],
            t,
        ))
}

// A tab row in small, as the sidebar draws it with the switch as it is:
// its status dot and name, and the quieter second line under them when on.
fn row_preview(two: bool, t: &Tokens) -> AnyElement {
    let bar = |w: f32, color: Hsla| div().w(px(w)).h(px(S4)).rounded(px(R_BAR)).bg(color);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S6))
        .w(px(S40 + S32))
        .h(px(H_CTRL_MD))
        .px(px(S8))
        .rounded(px(R_SM))
        .bg(t.bg_inset)
        .border_1()
        .border_color(t.border_subtle)
        .child(div().flex_none().size(px(S6)).rounded_full().bg(t.ok))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S4))
                .child(bar(S32, t.text_secondary))
                .when(two, |el| el.child(bar(S24 + S4, t.text_disabled))),
        )
        .into_any_element()
}

// Each cursor drawn in small, a character cell's size: a block that fills
// it, a bar down its left, a line along its foot.
fn cursor_mark(cursor: CursorChoice, color: Hsla) -> AnyElement {
    let (w, h) = (S8, ICON_SM);
    let shape = match cursor {
        CursorChoice::Block => div().size_full().rounded(px(R_BAR)).bg(color),
        CursorChoice::Bar => div().w(px(S2)).h_full().rounded(px(R_BAR)).bg(color),
        CursorChoice::Underline => div()
            .absolute()
            .bottom_0()
            .w_full()
            .h(px(S2))
            .rounded(px(R_BAR))
            .bg(color),
    };
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .child(shape)
        .into_any_element()
}

const MODES: [(ThemeChoice, &str); 3] = [
    (ThemeChoice::System, assets::MONITOR),
    (ThemeChoice::Light, "icons/sun.svg"),
    (ThemeChoice::Dark, "icons/moon.svg"),
];

fn mode_control(
    mode: ThemeChoice,
    slide: &Slide,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    segmented(
        MODES.map(|(choice, path)| {
            let chosen = choice == mode;
            let color = if chosen { t.text_primary } else { t.text_muted };
            let mark = icon(path, ICON, color).into_any_element();
            segment(
                ("mode", choice as usize),
                choice.label(),
                Some(mark),
                chosen,
                t,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.prefs.theme = choice;
                this.apply_theme(window, cx);
            }))
        }),
        slide,
        t,
    )
    .into_any_element()
}

// What a setting's row says: its label and one short line under it.
struct Words {
    label: &'static str,
    description: SharedString,
}

// A setting's label and its line, the control on the right, a hairline
// above every row but a card's first.
fn setting_row(words: Words, control: AnyElement, first: bool, t: &Tokens) -> Div {
    let Words { label, description } = words;
    let words = div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(S2))
        .child(
            div()
                .typ(Type::Body)
                .text_color(t.text_primary)
                .child(label),
        )
        .when(!description.is_empty(), |el| {
            el.child(prose_quiet_keys(&description, Type::Prose, t.text_muted, t))
        });
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S12))
        .min_h(px(H_SETTING_ROW))
        .py(px(S12))
        .when(!first, |el| el.border_t_1().border_color(t.divider))
        .child(div().flex_1().min_w_0().pr(px(S12)).child(words))
        .child(control)
}

// Any mark in a setting's tile: an agent's, an account's.
pub(super) fn mark_tile(mark: impl IntoElement, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(H_CTRL_SM))
        .rounded(px(R_SM))
        .bg(t.fill_rest)
        .child(mark)
}

// Who made a theme, as the gallery's heading names them: the people or
// group first in its credit, without the links and notes on where its
// colors came from that follow them.
fn short_credit(credit: &str) -> &str {
    let end = [" (", ";", ", after"]
        .iter()
        .filter_map(|cut| credit.find(cut))
        .min()
        .unwrap_or(credit.len());
    credit[..end].trim()
}

// A setting's label over what it does, the label in the primary tone and
// the words under it quieter, wrapping as they need.
pub(super) fn setting_words(label: &'static str, description: SharedString, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(S2))
        .child(
            div()
                .typ(Type::Body)
                .text_color(t.text_primary)
                .child(label),
        )
        // Keys named in it stay words: the control beside it leads.
        .when(!description.is_empty(), |el| {
            el.child(prose_quiet_keys(&description, Type::Prose, t.text_muted, t))
        })
}

// A row in a setting's card for one of its things (an agent, a set, a
// saved prompt, an account): the caller's mark, words and buttons on one
// line, under a line inset like the card's other rows, none on the card's
// first. `name` is what a screen reader calls the group.
pub(super) fn item_row(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    first: bool,
    t: &Tokens,
) -> Stateful<Div> {
    div()
        .id(id)
        .named_group(name)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S12))
        .min_h(px(H_SETTING_ROW))
        .py(px(S8))
        .when(!first, |el| el.border_t_1().border_color(t.divider))
}

// An item_row's words: its name over a line about it, which a narrow
// page cuts off at its end.
pub(super) fn item_words(
    name: impl Into<SharedString>,
    detail: Option<AnyElement>,
    t: &Tokens,
) -> Div {
    let name: SharedString = name.into();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(S2))
        .child(
            div()
                .truncate()
                .typ(Type::Body)
                .text_color(t.text_primary)
                .child(name),
        )
        .children(detail)
}

// A line about an item in the quiet tone: sans words, or with `mono` a
// path or a command.
pub(super) fn item_detail(text: impl Into<SharedString>, mono: bool, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    div()
        .min_w_0()
        .truncate()
        .typ(if mono { Type::Mono } else { Type::Small })
        .text_color(t.text_muted)
        .child(text)
}

// What a list in a card says while it has nothing in it, as one of its
// rows would sit.
pub(super) fn item_none(text: &'static str, t: &Tokens) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .min_h(px(H_SETTING_ROW))
        .border_t_1()
        .border_color(t.divider)
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(text)
        .into_any_element()
}

// A row tab stops at on its way to the theme cards or the list of keys
// (SettingsPage::cards_stop). A click on it leaves the keys where they
// were, as a click on any other row's words does.
fn stop(row: Div, id: &'static str, handle: &FocusHandle, label: &'static str) -> Stateful<Div> {
    row.id(id)
        .track_focus(handle)
        .named_group(label)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

// The words over a section's one card, off the card and in line with the
// words on it, where the heading above already names what the card holds,
// so there is no label: the keys' (with reset all beside them) and the
// accounts'. The keys' turn red when saving a key failed, since that is
// said nowhere else.
fn intro_row(words: String, error: bool, control: AnyElement, t: &Tokens) -> Div {
    let color = if error { t.danger_text } else { t.text_muted };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S24))
        .min_h(px(H_BUTTON_MD))
        .px(px(INSET_X))
        .pb(px(S8))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(prose_quiet_keys(&words, Type::Prose, color, t)),
        )
        .child(control)
}

// A theme as a card: the theme's own window in small, its name under it.
// The one picked wears a neutral ring and a check on a segment's knob, so
// the page's one accent mark is the keyboard's; the arrow keys' card a
// focus ring.
fn theme_card(
    p: &'static Palette,
    preview: AnyElement,
    chosen: bool,
    cursor: bool,
    t: &Tokens,
) -> Stateful<Div> {
    // Raised off the page like the settings' cards, with the same edge,
    // and a shade lighter under the pointer.
    let hover = t.raised.blend(t.hover);
    let credit = format!("By {}, {} license", short_credit(p.credit), p.license);
    div()
        .id(SharedString::from(p.id))
        .tooltip(tooltip(credit, None))
        .tooltip_show_delay(tooltip_delay())
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .p(px(S4))
        .rounded(px(R_MD))
        .bg(t.raised)
        .shadow(t.shadow(Elevation::Raised))
        .hover(move |s| s.bg(hover))
        // The window drawn once and reused (ThemePreview), under an edge in
        // plain black or white, so a theme as light or as dark as the page
        // still has one.
        .child(
            div()
                .relative()
                .flex_none()
                .w_full()
                .h(px(PREVIEW))
                .child(preview)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(R_SM))
                        .border_1()
                        .border_color(t.preview_edge),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .h(px(CARD_LABEL))
                .px(px(S6))
                .typ(Type::Body)
                .when(chosen, |el| el.font_weight(FontWeight::MEDIUM))
                .text_color(t.text_primary)
                .child(div().truncate().child(p.name)),
        )
        .when(chosen, |el| {
            el.child(focus_ring_at(R_MD, S4, t.text_muted)).child(
                div()
                    .absolute()
                    .top(px(S10))
                    .right(px(S10))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(ICON_LG))
                    .rounded_full()
                    .bg(t.knob)
                    .border_1()
                    .border_color(t.knob_edge)
                    .shadow(t.shadow(Elevation::Raised))
                    .child(icon("icons/check.svg", ICON_XS, t.text_primary)),
            )
        })
        .when(cursor && !chosen, |el| el.child(focus_ring(R_MD, t)))
        // The arrow keys on the picked card: a focus ring around its accent
        // ring, 2 px apart, so the keys' place always shows.
        .when(cursor && chosen, |el| {
            el.child(focus_ring_at(R_MD, S8, t.focus_ring))
        })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::Pixels;
    use kennel::agents::Program;

    use super::super::headless::Headless;
    use super::super::workspace::Overlay;
    use super::Prefs;
    use super::{
        ENTRIES, INSET_X, PALETTES, PANE_TOP, PopupList, S8, SEGMENTS_MAX, SWITCHES, Section,
        Setting, THEME_DARK, THEME_LIGHT, done_clear, galleries, in_view, landing, lines_label,
        moved, picked, short_credit,
    };

    #[test]
    fn the_gallery_names_who_made_a_theme_without_links_or_notes() {
        assert_eq!(
            short_credit("Pavel Pertsev (github.com/morhetz/gruvbox); terminal colors via a port"),
            "Pavel Pertsev"
        );
        assert_eq!(short_credit("folke (a link), after another theme"), "folke");
        assert_eq!(short_credit("kennel"), "kennel");
        for p in PALETTES {
            let who = short_credit(p.credit);
            assert!(!who.is_empty(), "{}", p.id);
            assert!(who.len() <= 48, "{}: {who}", p.id);
            for bad in ["(", ";", ".com", "/primer", "port"] {
                assert!(!who.contains(bad), "{}: {who}", p.id);
            }
        }
    }

    fn ids(n: usize, from: usize) -> Vec<&'static str> {
        PALETTES[from..from + n].iter().map(|p| p.id).collect()
    }

    #[test]
    fn arrow_keys_walk_the_galleries() {
        // Five dark cards in rows of three, then four light ones.
        let dark = ids(5, 0);
        let light = ids(4, 20);
        let shown = [dark.clone(), light.clone()];
        let go = |at: &str, key: &str| moved(&shown, 3, at, key);
        assert_eq!(go(dark[0], "left"), dark[0]);
        assert_eq!(go(dark[0], "right"), dark[1]);
        assert_eq!(go(dark[2], "right"), dark[3]);
        assert_eq!(go(dark[1], "down"), dark[4]);
        // The short last row: down from above its gap lands on its end.
        assert_eq!(go(dark[2], "down"), dark[4]);
        // Out of one gallery into the next, keeping the column.
        assert_eq!(go(dark[4], "down"), light[1]);
        assert_eq!(go(dark[4], "right"), light[0]);
        assert_eq!(go(light[0], "left"), dark[4]);
        assert_eq!(go(light[2], "up"), dark[4]);
        assert_eq!(go(light[0], "up"), dark[3]);
        assert_eq!(go(light[3], "down"), light[3]);
        assert_eq!(go(light[3], "up"), light[0]);
    }

    // "Show in Finder" moved from the nav's foot to its own row under
    // About, found by what people call the folder.
    #[test]
    fn the_settings_folder_is_found_under_about() {
        for word in ["folder", "finder", "config", "json"] {
            assert!(
                ENTRIES.iter().any(|e| e.setting == Setting::Folder
                    && e.section == Section::About
                    && e.matches(word)),
                "{word}"
            );
        }
    }

    #[test]
    fn memory_cpu_and_startup_find_the_footprint_under_about() {
        for word in ["memory", "cpu", "startup", "markdown", "version"] {
            let found: Vec<_> = ENTRIES.iter().filter(|e| e.matches(word)).collect();
            assert!(
                found.iter().any(|e| e.section == Section::About),
                "{word} finds nothing under About"
            );
        }
        assert_eq!(Section::ALL.last(), Some(&Section::About));
    }

    // The mini window's switch is under Notifications, found by what people
    // call such a window, and names its key.
    #[test]
    fn the_mini_window_switch_is_found_under_notifications() {
        assert!(SWITCHES.contains(&"mini"));
        for word in ["mini", "always on top", "float"] {
            let found: Vec<_> = ENTRIES.iter().filter(|e| e.matches(word)).collect();
            assert!(
                found.iter().any(|e| e.setting == Setting::Mini),
                "{word} finds no mini window"
            );
        }
        let entry = ENTRIES.iter().find(|e| e.setting == Setting::Mini).unwrap();
        assert_eq!(entry.section, Section::Notifications);
        let key = crate::keys::first("mini-window").expect("the key has a default");
        assert!(entry.description().contains(&key));
        // On Linux it is an ordinary window until the desktop is told to
        // keep it on top, so the line can't promise that.
        assert!(!entry.description().contains("above"));
    }

    // The picked theme's marks are neutral, and they show in every theme:
    // the check reads on its knob, and the ring round the card, the mark
    // that says which card is picked, stands off the page by the 3:1 a
    // state's mark needs (WCAG 1.4.11).
    #[test]
    fn the_picked_themes_ring_and_check_show_in_every_theme() {
        use super::super::color::{contrast, over};
        for p in PALETTES {
            let t = super::theme::derive(p, None);
            let check = contrast(t.text_primary, t.knob);
            assert!(check >= 4.5, "{}: check on its knob {check:.2}", p.id);
            let ring = contrast(over(t.text_muted, t.bg_pane), t.bg_pane);
            assert!(ring >= 3., "{}: ring on the page {ring:.2}", p.id);
        }
    }

    // A jump to the first section puts the page back at its top, and near
    // the page's end the pane goes only as far as it can.
    #[test]
    fn a_jump_keeps_within_the_pages_ends() {
        assert_eq!(landing(true, PANE_TOP, 10_000.), 0.);
        assert_eq!(landing(false, 2689., 900.), -900.);
    }

    thread_local! {
        static TITLES: RefCell<Vec<(Section, Pixels)>> = const { RefCell::new(Vec::new()) };
    }

    // Where a section's title was last laid out (section_heading).
    pub(super) fn drew_title(section: Section, top: Pixels) {
        TITLES.with(|titles| {
            let mut titles = titles.borrow_mut();
            titles.retain(|(s, _)| *s != section);
            titles.push((section, top));
        });
    }

    fn title_top(section: Section) -> Option<Pixels> {
        TITLES.with(|titles| {
            let titles = titles.borrow();
            titles.iter().find(|(s, _)| *s == section).map(|(_, y)| *y)
        })
    }

    fn pane_top(h: &mut Headless) -> Pixels {
        h.read(|this, _, _| match &this.overlay {
            Some(Overlay::Settings(page)) => page.scroll.bounds().top(),
            _ => panic!("settings closed"),
        })
    }

    // Each section picked in the nav, in any order and back to the first,
    // lands its title, as it is laid out, at one height under the pane's
    // top.
    #[test]
    fn every_section_title_lands_at_one_height() {
        let mut h = Headless::new();
        h.steps("settings");
        h.window.draw();
        let mut seen = Vec::new();
        for section in [
            Section::Tabs,
            Section::Appearance,
            Section::Terminal,
            Section::Notifications,
            Section::Appearance,
        ] {
            h.window
                .update(|this, window, cx| this.settings_nav(section, window, cx));
            h.window.draw();
            h.window.draw();
            let top = title_top(section).expect("the title was drawn") - pane_top(&mut h);
            seen.push((section, f32::from(top)));
        }
        let first = seen[0].1;
        assert!(first > 0., "{seen:?}");
        for (section, top) in &seen {
            assert!((top - first).abs() < 0.5, "{section:?}: {seen:?}");
        }
    }

    // Done keeps clear of window buttons on the right only when the
    // window is narrow enough that it would reach them.
    #[test]
    fn done_moves_in_only_when_it_would_reach_the_window_buttons() {
        let buttons = 100.;
        // No buttons, or a wide window: in line with the cards' controls.
        assert_eq!(done_clear(900., 800., 0.), 0.);
        assert_eq!(done_clear(1700., 800., buttons), 0.);
        // Narrow: Done ends S8 short of the buttons.
        let (island, inner) = (900., 800.);
        let clear = done_clear(island, inner, buttons);
        assert!(clear > 0.);
        let done_end = (island + inner) / 2. - INSET_X - clear;
        assert_eq!(done_end, island - S8 - buttons - S8);
    }

    fn list(h: &mut Headless) -> Option<(usize, PopupList)> {
        h.read(|this, _, _| match &this.overlay {
            Some(Overlay::Settings(page)) => page.popup.map(|at| (at, page.popup_list)),
            _ => None,
        })
    }

    // Claude, Codex and a shell are a segmented choice; with an agent of
    // your own "New tabs run" is a pop-up list: the arrows keep to its
    // lines, enter picks one and saves it, esc and a click close it.
    #[test]
    fn new_tabs_run_is_a_list_once_you_add_an_agent() {
        let mut h = Headless::new();
        h.steps("settings");
        let round = h.round("tab", 400);
        assert!(!round.iter().any(|f| f == "control:New tabs run"));
        assert!(round.iter().any(|f| f == "control:Claude"), "{round:?}");

        h.steps("presets=gemini");
        let all = h.read(|this, _, _| Program::all(&this.kennel.agents).len());
        assert_eq!(all, SEGMENTS_MAX + 1);
        h.tab_to("control:New tabs run");
        assert_eq!(list(&mut h), None);
        h.press("space");
        assert_eq!(list(&mut h), Some((0, PopupList::Programs)));
        h.press("up");
        assert_eq!(list(&mut h), Some((0, PopupList::Programs)));
        for _ in 0..all + 2 {
            h.press("down");
        }
        assert_eq!(list(&mut h), Some((all - 1, PopupList::Programs)));
        h.press("enter");
        assert_eq!(list(&mut h), None);
        let agent = h.read(|this, _, _| this.prefs.agent.clone());
        assert_eq!(agent.as_deref(), Some("gemini"));
        // Saved to desktop.json, which is written off the window's thread.
        let dir = h.read(|this, _, _| this.kennel.state_dir().to_path_buf());
        let mut saved = None;
        for _ in 0..200 {
            saved = crate::prefs::load(&dir).0.agent;
            if saved.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(saved.as_deref(), Some("gemini"));

        // Esc closes the list and leaves the page and the button.
        h.press("space");
        assert_eq!(list(&mut h), Some((all - 1, PopupList::Programs)));
        h.press("escape");
        assert_eq!(list(&mut h), None);
        assert!(h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Settings(_)))));
        assert_eq!(h.focused(), "control:New tabs run");

        // A click on a line picks it as enter does: Codex, a builtin.
        h.press("space");
        h.window
            .update(|this, window, cx| this.popup_pick(1, window, cx));
        h.window.draw();
        assert_eq!(list(&mut h), None);
        let (provider, agent) =
            h.read(|this, _, _| (this.prefs.provider, this.prefs.agent.clone()));
        assert_eq!(Program::Builtin(provider), Program::all(&[])[1]);
        assert_eq!(agent, None);
    }

    #[test]
    fn a_section_shows_while_any_of_it_is_between_the_panes_top_and_foot() {
        // A pane from 100 to 700.
        let shows = |heading, next| in_view(heading, next, 100., 700.);
        // Its heading on screen, the next one below the foot or not drawn.
        assert!(shows(Some(300.), Some(Some(900.))));
        assert!(shows(Some(300.), Some(None)));
        // Scrolled up past its heading, with its rows still on screen.
        assert!(shows(Some(-400.), Some(Some(250.))));
        // Scrolled away above: the next heading has passed the top.
        assert!(!shows(Some(-400.), Some(Some(50.))));
        // Still below the foot.
        assert!(!shows(Some(750.), Some(Some(1200.))));
        // The last section, once its heading is above the foot.
        assert!(shows(Some(-2000.), None));
        assert!(!shows(Some(701.), None));
        // Before the page has been laid out, nothing shows.
        assert!(!shows(None, None));
    }

    // The themes picked when the page opened lead their galleries, and
    // every other card keeps its order behind them.
    #[test]
    fn the_picked_themes_lead_their_galleries() {
        let ids = |g: &[(bool, Vec<&'static super::Palette>)], dark: bool| -> Vec<&'static str> {
            g.iter()
                .find(|(d, _)| *d == dark)
                .map(|(_, cards)| cards.iter().map(|p| p.id).collect())
                .unwrap_or_default()
        };
        let plain = galleries(true, "", &[]);
        let led = galleries(true, "", &["nord", "solarized-light"]);
        let (dark, light) = (ids(&led, true), ids(&led, false));
        assert_eq!(dark[0], "nord");
        assert_eq!(light[0], "solarized-light");
        let rest: Vec<_> = ids(&plain, true)
            .into_iter()
            .filter(|id| *id != "nord")
            .collect();
        assert_eq!(dark[1..], rest[..]);
        // A filter that leaves the lead out shows its cards as they are.
        let found = galleries(true, "tokyo", &["nord"]);
        assert_eq!(ids(&found, true), ids(&galleries(true, "tokyo", &[]), true));
    }

    #[test]
    fn the_filter_finds_settings_and_themes() {
        let all = galleries(true, "", &[]);
        assert_eq!(all.len(), 2);
        assert!(all[0].0, "the side in use comes first");
        assert_eq!(all[0].1.len() + all[1].1.len(), PALETTES.len());
        let nord = galleries(false, "nord", &[]);
        assert_eq!(nord.len(), 1);
        assert_eq!(nord[0].1[0].id, "nord");
        // Rosé pine is found without its accent.
        let rose = galleries(true, "rose pine", &[]);
        assert_eq!(rose.iter().map(|(_, c)| c.len()).sum::<usize>(), 3);
        assert_eq!(galleries(true, "theme", &[])[0].1.len(), 22);
        assert!(galleries(true, "notify", &[]).is_empty());
        let found: Vec<_> = ENTRIES
            .iter()
            .filter(|e| e.matches("sleep"))
            .map(|e| e.setting)
            .collect();
        // Sleeping tabs' screens, and keeping the computer from sleeping, are
        // found by "sleep" too.
        assert_eq!(
            found,
            [
                Setting::HideAsleep,
                Setting::SleepIdle,
                Setting::SleepTight,
                Setting::KeepScreens,
                Setting::KeepAwake,
                Setting::AwayBrake,
                Setting::Reserve,
                Setting::LoopStop
            ]
        );
    }

    #[test]
    fn the_terminal_settings_are_found_under_terminal() {
        let section: Vec<_> = ENTRIES
            .iter()
            .filter(|e| e.section == Section::Terminal)
            .collect();
        assert_eq!(
            section.iter().map(|e| e.setting).collect::<Vec<_>>(),
            [
                Setting::FontFamily,
                Setting::FontSize,
                Setting::LineHeight,
                Setting::Cursor,
                Setting::CursorBlink,
                Setting::Scrollback,
                Setting::OptionAsMeta,
                Setting::PlainClick,
                Setting::Editor,
                Setting::ProgramCopy,
                Setting::ResumePrograms,
            ]
        );
        assert!(section.iter().all(|e| e.matches("terminal")));
        assert_eq!(lines_label(1_000), "1,000");
        assert_eq!(lines_label(20_000), "20,000");
        assert_eq!(lines_label(500), "500");
    }

    // What Background held is under Notifications and Usage, each row
    // found by its own label, as is every row moved into Terminal.
    #[test]
    fn moved_rows_are_found_where_they_went() {
        let under = |section: Section| -> Vec<Setting> {
            ENTRIES
                .iter()
                .filter(|e| e.section == section)
                .map(|e| e.setting)
                .collect()
        };
        assert_eq!(
            under(Section::Notifications),
            [
                Setting::Notify,
                Setting::Sound,
                Setting::Badge,
                Setting::Tray,
                Setting::Mini,
                Setting::RemindAfter
            ]
        );
        assert_eq!(
            under(Section::Usage),
            [
                Setting::ClaudeUsage,
                Setting::AutoContinue,
                Setting::AwayBrake,
                Setting::AwayAfter,
                Setting::Reserve,
                Setting::LoopStop
            ]
        );
        for section in [Section::Terminal, Section::Notifications, Section::Usage] {
            for entry in ENTRIES.iter().filter(|e| e.section == section) {
                let label = entry.label.to_lowercase();
                assert!(entry.matches(&label), "{label}");
            }
        }
    }

    // The scrollback's note says what 10,000 lines of a 200 column tab
    // take, from the size of a cell (kennel::term's tests check it).
    #[test]
    fn the_scrollback_note_says_what_a_full_one_takes() {
        let cell = std::mem::size_of::<alacritty_terminal::term::cell::Cell>();
        let megabytes = 10_000 * 200 * cell / 1_000_000;
        let entry = ENTRIES
            .iter()
            .find(|e| e.setting == Setting::Scrollback)
            .unwrap();
        assert!(
            entry.description.contains(&format!("about {megabytes} MB")),
            "{megabytes}"
        );
    }

    #[test]
    fn the_loop_stop_says_the_count_it_goes_by() {
        let entry = ENTRIES
            .iter()
            .find(|e| e.setting == Setting::LoopStop)
            .unwrap();
        let count = format!("fails {} turns in a row", crate::brake::LOOP_CALLS);
        assert!(entry.description.contains(&count), "{}", entry.description);
        // Each new brake is found by what people call it, and by "brake".
        let finds = |word: &str, setting: Setting| {
            ENTRIES
                .iter()
                .any(|e| e.setting == setting && e.matches(word))
        };
        for word in ["loop", "stuck", "brake"] {
            assert!(finds(word, Setting::LoopStop), "{word}");
        }
        for word in ["reserve", "keep", "brake"] {
            assert!(finds(word, Setting::Reserve), "{word}");
        }
    }

    #[test]
    fn a_pick_this_version_lacks_reads_as_kennels_own() {
        let prefs = Prefs {
            theme_dark: "paper-2030".into(),
            theme_light: "rose-pine-dawn".into(),
            ..Prefs::default()
        };
        assert_eq!(picked(&prefs, true).id, THEME_DARK);
        assert_eq!(picked(&prefs, false).id, "rose-pine-dawn");
        let gone = Prefs {
            theme_light: String::new(),
            ..Prefs::default()
        };
        assert_eq!(picked(&gone, false).id, THEME_LIGHT);
    }
}
