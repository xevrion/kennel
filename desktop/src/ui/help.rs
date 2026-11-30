use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;

use super::controls::{
    arrows_chip, chord, empty_state, filter_field, keycap, lift, quoted, section_label,
    sheet_header, sheet_header_noted,
};
use super::style::px;
use super::style::{H_LIST_ROW, INSET_X, R_SM, S2, S4, S6, S12, S16, S24, S32, Type, TypeExt};
use super::theme::{self, Tokens};
use super::toasts;
use super::workspace::Workspace;
use crate::keymap_file::{self, Problem};
use crate::terminal::link_click;
use crate::{keys, platform};

const ICON_KEYS: &str = "icons/keyboard.svg";

// What a line shows, muted, for a key keys.json took away.
const NO_KEY: &str = "No key";

// After the title, where there is room for it.
const NOTE: &str = "Everything kennel does from the keyboard";

// A line's keys, by the ids in keys.rs, so a key changed in keys.json shows
// here too.
enum Keys {
    // The main key of each, side by side: alt+j for next, alt+k for
    // previous.
    Main(&'static [&'static str]),
    // Every key of one: alt+q and ctrl+shift+q.
    Every(&'static str),
    // One's main key, then another's: alt+n then alt+b.
    Then(&'static str, &'static str),
    // The nine tabs' keys, as ctrl+1–9.
    Numbers,
    // Keys nobody changes: tab in the picker, enter in the find bar.
    Fixed(&'static [&'static str]),
    // What closes a dialog, a menu or a sheet: esc, and the system's own
    // second key where it has one (the Mac's cmd+.).
    Cancel,
}

impl Keys {
    // What the line shows: alternatives side by side, and a chord as one
    // entry with its keys joined by " then ". A chord missing a key is no
    // chord at all. One of a pair missing its key leaves NO_KEY in its
    // place, so "Next and previous tab" never shows alt+k alone as if it
    // did both.
    fn shown(&self) -> Vec<String> {
        match self {
            Keys::Main(ids) => {
                let mains: Vec<Option<String>> = ids.iter().map(|id| keys::first(id)).collect();
                if mains.iter().all(Option::is_none) {
                    return Vec::new();
                }
                mains
                    .into_iter()
                    .map(|main| main.unwrap_or_else(|| NO_KEY.to_string()))
                    .collect()
            }
            Keys::Every(id) => keys::shown(id),
            Keys::Then(a, b) => match (keys::first(a), keys::first(b)) {
                (Some(a), Some(b)) => vec![format!("{a} then {b}")],
                _ => Vec::new(),
            },
            Keys::Numbers => keys::tab_numbers(),
            Keys::Fixed(keys) => keys.iter().map(|key| fixed(key, keys::system())).collect(),
            Keys::Cancel => cancel_keys(keys::system()),
        }
    }

    // The id whose action a click on the line runs: the first one named.
    fn first_id(&self) -> Option<&'static str> {
        match self {
            Keys::Main(ids) => ids.first().copied(),
            Keys::Every(id) | Keys::Then(id, _) => Some(id),
            Keys::Numbers | Keys::Fixed(_) | Keys::Cancel => None,
        }
    }
}

// A key nobody changes, written as the system writes its keys, as every
// other line's are: shift+enter is ⇧↩ on a Mac and Shift+Enter elsewhere. What isn't a key (agent:codex,
// 1-9) stays as it is, and a modifier held alone is its glyph there.
fn fixed(text: &str, system: crate::platform::System) -> String {
    use crate::platform::System;
    // The key a Mac calls delete is backspace.
    let text = match (system, text) {
        (System::Mac, "delete") => "backspace",
        _ => text,
    };
    if let Ok(key) = keys::Key::parse(text, system) {
        return key.label(system);
    }
    let glyph = match (system, text) {
        (System::Mac, "ctrl") => "⌃",
        (System::Mac, "alt") => "⌥",
        (System::Mac, "shift") => "⇧",
        (System::Mac, "cmd") => "⌘",
        (_, "ctrl") => "Ctrl",
        (_, "alt") => "Alt",
        (_, "shift") => "Shift",
        (System::Linux, "cmd") => "Super",
        (System::Windows, "cmd") => "Win",
        _ => text,
    };
    glyph.to_string()
}

// esc, then the system's own, labeled as the system labels keys.
fn cancel_keys(system: crate::platform::System) -> Vec<String> {
    let more = crate::platform::cancel_keys(system);
    std::iter::once("escape")
        .chain(more.iter().copied())
        .filter_map(|text| keys::Key::parse(text, system).ok())
        .map(|key| key.label(system))
        .collect()
}

// One line of the sheet: what it does, its keys, and whether a click on it
// runs what its first key does. A line whose keys only mean something in
// one place (the picker, the new tab dialog, a sleeping tab's card, the
// find bar) runs nothing and stays text, and so do this sheet itself and
// the lines that stop something at once with no way back: quitting, and
// sleeping a tab that may be in the middle of a turn.
struct Line {
    action: &'static str,
    keys: Keys,
    runs: bool,
    // It acts on the open tab, so with none, as on a first run, it stays
    // text rather than answer a click with nothing.
    needs_tab: bool,
    // Only a Mac has a key for it by default (line-start and the like,
    // which other systems do with home, end and ctrl with an arrow), so
    // with no key it is left off rather than read "No key".
    keyed_only: bool,
}

impl Line {
    const fn new(action: &'static str, keys: Keys, runs: bool) -> Line {
        Line {
            action,
            keys,
            runs,
            needs_tab: false,
            keyed_only: false,
        }
    }

    const fn on_tab(action: &'static str, keys: Keys, runs: bool) -> Line {
        Line {
            needs_tab: true,
            ..Line::new(action, keys, runs)
        }
    }

    const fn keyed(action: &'static str, keys: Keys) -> Line {
        Line {
            keyed_only: true,
            ..Line::new(action, keys, TEXT)
        }
    }

    // A line about the dialog the line above it opens: "There, …".
    fn goes_on(&self) -> bool {
        self.action.starts_with("There, ")
    }

    fn shows(&self) -> bool {
        !self.keyed_only || !self.keys.shown().is_empty()
    }

    fn tryable(&self, has_tab: bool) -> bool {
        self.runs && (has_tab || !self.needs_tab)
    }

    fn run(&self) -> Option<&'static dyn Action> {
        self.runs
            .then(|| self.keys.first_id())
            .flatten()
            .and_then(keys::action)
    }
}

const RUNS: bool = true;
const TEXT: bool = false;

// The daily keys first: new, switch, sleep and wake, then sessions, the
// inbox and what a tab can do. Worktrees, races and undo have a group of
// their own further on.
const TABS: [Line; 41] = [
    Line::new("New tab", Keys::Main(&["new-tab"]), RUNS),
    // The dialog's field and run choice no longer spell these out over
    // themselves, so they are here.
    Line::new(
        "There, recent folders and sets, or the rest of a path",
        Keys::Fixed(&["tab"]),
        TEXT,
    ),
    Line::new(
        "There, what the tab runs",
        Keys::Fixed(&["up", "down"]),
        TEXT,
    ),
    Line::new(
        "Go to a tab or folder by name",
        Keys::Main(&["quick-switch"]),
        RUNS,
    ),
    Line::new(
        "Go to the tab that needs you",
        Keys::Main(&["needs-you"]),
        RUNS,
    ),
    Line::on_tab(
        "Next and previous tab",
        Keys::Main(&["next-tab", "prev-tab"]),
        RUNS,
    ),
    Line::on_tab(
        "Peek at the tab you were on before, until you let go",
        Keys::Main(&["peek-tab"]),
        RUNS,
    ),
    Line::new("Jump to a tab", Keys::Numbers, TEXT),
    Line::new(
        "Hold to see each tab's number",
        Keys::Fixed(&["ctrl"]),
        TEXT,
    ),
    Line::new("Sleep the tab", Keys::Main(&["sleep-tab"]), TEXT),
    Line::new("Wake a sleeping tab", Keys::Main(&["wake-tab"]), TEXT),
    Line::new(
        "Sleep every idle tab but this one",
        Keys::Main(&["sleep-idle"]),
        RUNS,
    ),
    Line::on_tab("Close the tab", Keys::Main(&["close-tab"]), RUNS),
    Line::new(
        "Reopen the tab you closed",
        Keys::Main(&["reopen-tab"]),
        RUNS,
    ),
    Line::on_tab("Rename the tab", Keys::Main(&["rename-tab"]), RUNS),
    Line::on_tab("Note on the tab", Keys::Main(&["note-tab"]), RUNS),
    Line::on_tab(
        "Move the tab down and up",
        Keys::Main(&["move-tab-down", "move-tab-up"]),
        RUNS,
    ),
    Line::new("Open a session", Keys::Main(&["open-session"]), RUNS),
    Line::new(
        "There, search inside the sessions and tabs",
        Keys::Fixed(&["tab"]),
        TEXT,
    ),
    Line::new(
        "Filter sessions by agent, by where they ran",
        Keys::Fixed(&["agent:codex", "in:api"]),
        TEXT,
    ),
    Line::new(
        "Filter sessions by account, by how recent",
        Keys::Fixed(&["acct:work", "since:2d"]),
        TEXT,
    ),
    Line::new(
        "Filter sessions written in the last 2 minutes, cut off mid-turn",
        Keys::Fixed(&["live", "cut"]),
        TEXT,
    ),
    Line::new(
        "Filter sessions that edited a file",
        Keys::Fixed(&["file:src/x.rs"]),
        TEXT,
    ),
    Line::new(
        "Every session, by project, by day or what it used",
        Keys::Main(&["library"]),
        RUNS,
    ),
    Line::new(
        "Library: this project, agent, view, usage's days",
        Keys::Main(&[
            "library-folder",
            "library-agent",
            "library-days",
            "library-span",
        ]),
        TEXT,
    ),
    Line::new(
        "Selected session: fork a claude one into a tab",
        Keys::Main(&["session-fork"]),
        TEXT,
    ),
    Line::new(
        "Selected session: copy its id, its file's path",
        Keys::Main(&["session-copy-id", "session-copy-path"]),
        TEXT,
    ),
    Line::new(
        "Inbox: what finished, asked or exited",
        Keys::Main(&["inbox"]),
        RUNS,
    ),
    Line::new(
        "In the inbox: snooze the tab, mark all read",
        Keys::Fixed(&["s", "r"]),
        TEXT,
    ),
    Line::new(
        "Inbox and timeline: copy what the turn did as Markdown",
        Keys::Main(&["copy-receipt"]),
        TEXT,
    ),
    Line::on_tab(
        "Snooze the tab: 30 min, 1 hour, until you open it, off",
        Keys::Main(&["snooze-tab"]),
        RUNS,
    ),
    Line::on_tab(
        "Notify me when the tab prints some text",
        Keys::Main(&["watch-tab"]),
        RUNS,
    ),
    Line::on_tab(
        "Send a message when the agent is free",
        Keys::Main(&["queue-message"]),
        RUNS,
    ),
    // The composer's foot no longer spells these out, so they are here.
    Line::new(
        "There, send or queue it, and a new line",
        Keys::Fixed(&["enter", "shift+enter"]),
        TEXT,
    ),
    Line::on_tab(
        "Type a saved prompt into the tab; a digit picks one",
        Keys::Main(&["saved-prompts"]),
        RUNS,
    ),
    Line::on_tab(
        "Copy the agent's last answer, as it wrote it",
        Keys::Main(&["copy-answer"]),
        RUNS,
    ),
    Line::on_tab(
        "Open the tab's folder in your editor",
        Keys::Main(&["open-in-editor"]),
        RUNS,
    ),
    Line::new(
        "New tab that starts on a task",
        Keys::Then("new-tab", "focus-task"),
        TEXT,
    ),
    Line::new(
        "New tab running another agent",
        Keys::Then("new-tab", "more-agents"),
        TEXT,
    ),
    Line::on_tab(
        "Continue the session in another agent or account",
        Keys::Main(&["hand-off"]),
        RUNS,
    ),
    Line::on_tab(
        "Switch this tab's account: continue on another, or a new tab there",
        Keys::Main(&["switch-account"]),
        RUNS,
    ),
];

const LATER: [Line; 6] = [
    Line::new(
        "New tab in a Git worktree",
        Keys::Then("new-tab", "toggle-worktree"),
        TEXT,
    ),
    Line::new(
        "Race one task across agents, each in its own worktree",
        Keys::Then("new-tab", "toggle-race"),
        TEXT,
    ),
    // No key on Windows unless keys.json gives it one.
    Line::keyed("Compare a race's lanes", Keys::Main(&["compare-race"])),
    Line::new(
        "In a race: a lane's files, keep its work",
        Keys::Fixed(&["enter", "k"]),
        TEXT,
    ),
    Line::new(
        "Who wrote a line, and ask that agent why",
        Keys::Main(&["who-wrote"]),
        RUNS,
    ),
    Line::on_tab(
        "Undo what an agent did, from the tab's timeline",
        Keys::Main(&["timeline"]),
        RUNS,
    ),
];

const FOLDERS: [Line; 1] = [Line::new("New folder", Keys::Main(&["new-folder"]), RUNS)];

const PANES: [Line; 8] = [
    Line::on_tab(
        "Split the pane, and pick a tab for the new one",
        Keys::Main(&["split-pane"]),
        RUNS,
    ),
    Line::on_tab(
        "Close the pane, its tab keeps running",
        Keys::Main(&["close-pane"]),
        RUNS,
    ),
    Line::new(
        "Go to the pane left, right, above, below",
        Keys::Main(&[
            "focus-pane-left",
            "focus-pane-right",
            "focus-pane-up",
            "focus-pane-down",
        ]),
        TEXT,
    ),
    Line::on_tab(
        "Show only this pane, or every pane again",
        Keys::Main(&["zoom-pane"]),
        RUNS,
    ),
    Line::new(
        "Workspaces: switch, make, rename, delete",
        Keys::Main(&["workspaces"]),
        RUNS,
    ),
    Line::new(
        "Next and previous workspace",
        Keys::Main(&["next-workspace", "prev-workspace"]),
        RUNS,
    ),
    Line::new(
        "In the workspaces: go to one, new, rename, account",
        Keys::Fixed(&["1-9", "n", "r", "a"]),
        TEXT,
    ),
    Line::new(
        "In the workspaces: reorder, delete",
        Keys::Fixed(&["shift+up", "shift+down", "delete"]),
        TEXT,
    ),
];

const VIEW: [Line; 22] = [
    Line::new(
        "Show or hide the sidebar",
        Keys::Main(&["toggle-sidebar"]),
        RUNS,
    ),
    Line::new("Full screen", Keys::Main(&["full-screen"]), RUNS),
    Line::new(
        "Show or hide the mini window",
        Keys::Main(&["mini-window"]),
        RUNS,
    ),
    Line::on_tab(
        "Look at the tab's images",
        Keys::Main(&["show-images"]),
        RUNS,
    ),
    Line::new("Between the images", Keys::Fixed(&["left", "right"]), TEXT),
    Line::new(
        "Hide or show sleeping tabs",
        Keys::Main(&["hide-sleeping"]),
        RUNS,
    ),
    Line::new(
        "Plan usage: Claude and Codex limits and each tab's share",
        Keys::Main(&["show-usage"]),
        RUNS,
    ),
    Line::new(
        "Terminal font bigger, smaller, reset",
        Keys::Main(&["zoom-in", "zoom-out", "zoom-reset"]),
        TEXT,
    ),
    Line::new(
        "Everything bigger, smaller, reset",
        Keys::Main(&["interface-bigger", "interface-smaller", "interface-reset"]),
        TEXT,
    ),
    Line::new("Scroll back", Keys::Fixed(&["shift+pgup"]), TEXT),
    Line::keyed(
        "Clear the screen and scrollback",
        Keys::Main(&["clear-screen"]),
    ),
    Line::keyed(
        "Reset a terminal a program left stuck",
        Keys::Main(&["reset-terminal"]),
    ),
    Line::keyed(
        "Select all the terminal's text",
        Keys::Main(&["select-all"]),
    ),
    Line::keyed(
        "To the line's start and end",
        Keys::Main(&["line-start", "line-end"]),
    ),
    Line::keyed(
        "Back and forward a word",
        Keys::Main(&["word-back", "word-forward"]),
    ),
    Line::keyed(
        "Delete back to the line's start",
        Keys::Main(&["delete-to-line-start"]),
    ),
    Line::new("Find in the terminal", Keys::Main(&["find"]), TEXT),
    Line::new(
        "Older and newer match",
        Keys::Fixed(&["enter", "shift+enter"]),
        TEXT,
    ),
    Line::new(
        "Match case and regex in find",
        Keys::Main(&["find-case", "find-regex"]),
        TEXT,
    ),
    Line::new(
        "Label paths, links, hashes and ids to open",
        Keys::Main(&["hints"]),
        TEXT,
    ),
    Line::new(
        "With a label's keys, copy instead of open",
        Keys::Fixed(&["shift"]),
        TEXT,
    ),
    Line::new(
        "Before a label, ask who wrote that file",
        Keys::Fixed(&["w"]),
        TEXT,
    ),
];

const APP: [Line; 5] = [
    Line::new("Settings", Keys::Main(&["settings"]), RUNS),
    Line::new("All keys", Keys::Main(&["help"]), TEXT),
    // From there tab goes on through the buttons, and esc comes back.
    Line::new(
        "To the buttons, then tab between them",
        Keys::Main(&["focus-controls"]),
        TEXT,
    ),
    Line::new("Close a dialog, menu or sheet", Keys::Cancel, TEXT),
    Line::new("Quit", Keys::Every("quit"), TEXT),
];

// What the registry has that the sheet leaves out: keys that do what you
// would guess (copy, paste, try again on a failed tab's card, which says
// so), and close-window, which has no key on Linux.
#[cfg(test)]
const NOT_ON_THE_SHEET: [&str; 5] = ["copy", "paste", "retry-tab", "close-window", "env-save"];

// The groups in the order they are drawn: the first fills column one, the
// rest stack in column two, and a filter lists what is left in one.
const GROUPS: [(&str, &[Line]); 6] = [
    ("Tabs", &TABS),
    ("Folders", &FOLDERS),
    ("Panes and workspaces", &PANES),
    ("View", &VIEW),
    ("Worktrees, races and undo", &LATER),
    ("App", &APP),
];

// What the mouse does that no key does.
const MOUSE: [&str; 13] = [
    "Middle-click a tab to close it",
    "Drag a tab onto a workspace's name over the list to move it there",
    "Right-click a folder to save its tabs as a set, which the new tab dialog opens again",
    "Drag a tab onto a folder to put it there",
    "Drag a tab onto the terminal to show it there, or by an edge beside it",
    "Drag a pane by the map in its header to swap or move it, or onto the list to close it",
    "Drag one of the selected tabs to move them all",
    "Hold a dragged tab over a folded folder to open it",
    "Click a folder's name to fold it open or shut",
    "Double-click a tab, or its name over the pane, to rename it",
    "Click the path over the pane to copy it",
    "Drop files on a tab to paste their paths",
    "Hold shift to select text in an app that uses the mouse",
];

// MOUSE with the selecting click first and the click that opens links
// last, named as this system writes them. `plain`: settings' "Open links
// with a plain click".
fn mouse_tips(plain: bool) -> Vec<String> {
    let click = link_click(platform::SYSTEM);
    let select = format!("{click} tabs to select several, shift+click for a range");
    let open = format!(
        "{} a link, or a path with a line, to open it",
        if plain { "Click" } else { click }
    );
    std::iter::once(select)
        .chain(MOUSE.iter().map(|tip| tip.to_string()))
        .chain(console_tip(platform::SYSTEM).map(String::from))
        .chain(std::iter::once(open))
        .collect()
}

// Where ctrl+c and a right click copy and paste in a terminal, as
// Windows' own terminals do (platform::right_click). ctrl+c is no key in
// keys.rs, so it is written out.
fn console_tip(system: platform::System) -> Option<&'static str> {
    (platform::right_click(system, false) == platform::Console::Paste).then_some(
        "With text selected, ctrl+c or a right-click copies it; with none, a right-click pastes",
    )
}

// Below this window width the two columns stack and the sheet scrolls:
// narrower, a column would leave its longest keys too little room to stay
// on one line.
const TWO_COLUMNS: f32 = 1000.;
// A line is a palette row's height, so the sheet reads like the other lists.
const ROW: f32 = H_LIST_ROW;
// The share of a line its keys may take before they wrap; every default
// line's fit in a good deal less (lines_keep_their_keys_on_one_line).
const KEYS_MAX: f32 = 0.6;
// The fade over the bottom of the sheet, hinting at more below when the
// window is too short for it.
const FADE: f32 = 16.;
// The filter field in the title row.
const FILTER_WIDTH: f32 = 240.;
// Between one group of lines and the next, so each reads as its own
// section at a glance.
const GROUP_GAP: f32 = S24;
// Where a filter that matches nothing says so.
const EMPTY_HEIGHT: f32 = 120.;

// A line's place: its group in GROUPS, and its place in the group.
type At = (usize, usize);

impl Workspace {
    fn help_query(&self, cx: &App) -> String {
        self.help_filter.read(cx).value().to_string()
    }

    // The lines the filter leaves that a click or enter can run, in the
    // order the arrow keys walk them: the order the groups are drawn in.
    fn help_tryable(&self, cx: &App) -> Vec<At> {
        let words = query_words(&self.help_query(cx));
        let has_tab = self.kennel.tab().is_some();
        GROUPS
            .iter()
            .enumerate()
            .flat_map(|(g, &(_, lines))| {
                let words = &words;
                lines
                    .iter()
                    .enumerate()
                    .filter(move |(_, line)| {
                        line.tryable(has_tab) && line.shows() && fits(words, &line_words(line))
                    })
                    .map(move |(i, _)| (g, i))
            })
            .collect()
    }

    // The line the arrow keys are on: the one they moved to while this
    // filter showed, else with a filter typed the first line it leaves,
    // else none, so enter only closes the sheet.
    fn help_selected(&self, cx: &App) -> Option<At> {
        let query = self.help_query(cx);
        let tryable = self.help_tryable(cx);
        let last = tryable.len().checked_sub(1)?;
        match &self.help_cursor {
            Some((seen, at)) if *seen == query => Some(tryable[(*at).min(last)]),
            _ if !query.trim().is_empty() => Some(tryable[0]),
            _ => None,
        }
    }

    pub(super) fn step_help(&mut self, step: isize, cx: &App) {
        let query = self.help_query(cx);
        let tryable = self.help_tryable(cx);
        let Some(last) = tryable.len().checked_sub(1) else {
            return;
        };
        let at = self
            .help_selected(cx)
            .and_then(|at| tryable.iter().position(|&a| a == at));
        let next = match at {
            Some(at) => (at as isize + step).clamp(0, last as isize) as usize,
            None if step > 0 => 0,
            None => last,
        };
        self.help_cursor = Some((query, next));
    }

    // Enter on the key sheet: runs the line the arrow keys are on, or with
    // none, closes the sheet.
    pub(super) fn run_help(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        match self.help_selected(cx) {
            Some((g, i)) => self.try_line(&GROUPS[g].1[i], window, cx),
            None => self.close_overlay(window, cx),
        }
    }

    // The sheet closes and the line's action runs as if its key were
    // pressed. It is sent while the sheet still has the focus, from where it
    // reaches the window's own handlers whatever takes the focus next, and
    // arrives once the sheet is gone.
    fn try_line(&mut self, line: &Line, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(action) = line.run() {
            window.dispatch_action(action.boxed_clone(), cx);
        }
        self.close_overlay(window, cx);
    }

    pub(super) fn render_help(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let wide = window.viewport_size().width >= px(TWO_COLUMNS);
        let filter = self.help_filter.clone();
        let query = self.help_query(cx);
        let words = query_words(&query);
        let selected = self.help_selected(cx);
        let has_tab = self.kennel.tab().is_some();
        // The filter has the keys the whole time the sheet is open, so a
        // ring round it would say nothing: it stays the quiet field.
        let field = filter_field(&filter, "Filter keys", false, &t)
            .flex_none()
            .w(px(FILTER_WIDTH));
        // The sheet's own padding is S12; the header reaches past it to the
        // sheet's edges so it starts where every other sheet's does. enter
        // and esc mean what they do in every palette (enter runs the line
        // you are on, esc clears the filter, then closes), so the header
        // spells out neither. Beside the filter in a narrow window the note
        // would only show cut off; the title says enough there.
        let header = if wide {
            sheet_header_noted(ICON_KEYS, "All keys", NOTE, &t)
        } else {
            sheet_header(ICON_KEYS, "All keys", &t).child(div().flex_1())
        };
        let title = header.mx(px(-S12)).pr(px(S16)).child(field);
        let groups: Vec<Option<Div>> = GROUPS
            .iter()
            .enumerate()
            .map(|(g, &(name, lines))| {
                let shown: Vec<AnyElement> = lines
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| line.shows() && fits(&words, &line_words(line)))
                    .map(|(i, line)| {
                        let lit = selected == Some((g, i));
                        self.render_line(line, (g, i), lit, has_tab, &t, cx)
                    })
                    .collect();
                (!shown.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .child(section_label(name, &t))
                        .children(shown)
                })
            })
            .collect();
        let mouse: Vec<String> = mouse_tips(crate::terminal::plain_click(cx))
            .into_iter()
            .filter(|text| fits(&words, &text_words(text)))
            .collect();
        let found = !mouse.is_empty() || groups.iter().any(Option::is_some);
        let filtered = !words.is_empty();
        let mouse = (!mouse.is_empty()).then(|| mouse_lines(mouse, &t));
        let mut groups = groups.into_iter().flatten();
        // Unfiltered, the tabs group fills column one and the rest stack in
        // column two. Filtered, every match lists in column one, so the
        // results start where the eye does, and the empty column two keeps
        // column one's width.
        let (first, second) = if filtered {
            let first = column(wide)
                .gap(px(GROUP_GAP))
                .children(groups)
                .children(mouse);
            (first, column(wide))
        } else {
            // Where your own keys go, under the tabs while there is room
            // beside them, else last.
            let footer = self.keys_file_line(&t);
            let (beside, last) = if wide {
                (Some(footer), None)
            } else {
                (None, Some(footer))
            };
            let first = column(wide)
                .gap(px(GROUP_GAP))
                .children(groups.next())
                .children(beside);
            (
                first,
                column(wide)
                    .gap(px(GROUP_GAP))
                    .children(groups)
                    .children(mouse)
                    .children(self.render_replay(&t, cx))
                    .children(last),
            )
        };
        // Two columns fit a laptop screen; stacked, or in a window too short,
        // the list scrolls.
        let body = if found {
            // min_w_0 here and on the box around it: without them the list
            // is as wide as its longest line, since lines don't wrap, and the
            // right column runs off the sheet with its keys.
            let list = div()
                .id("keys")
                .flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.help_scroll)
                .pb(px(FADE))
                .map(|el| {
                    if wide {
                        el.gap(px(S32))
                    } else {
                        el.flex_col().gap(px(S16))
                    }
                })
                .child(first)
                .when(wide || !filtered, |el| el.child(second));
            // The fade alone hid that there is more below.
            div()
                .relative()
                .flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(super::scroll::elastic("keys-band", &self.help_scroll, list))
                .vertical_scrollbar(&self.help_scroll)
                .into_any_element()
        } else {
            div()
                .id("keys")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(EMPTY_HEIGHT))
                .child(empty_state(
                    IconName::Search.path(),
                    format!("No key does {}", quoted(&query)),
                    "Try a word like sleep or folder",
                    &t,
                ))
                .into_any_element()
        };
        let surface = t.overlay;
        // Side by side the sheet keeps 20 px under it, the fade's 16 and
        // these 4; stacked, the list runs to the surface's edge.
        div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(S16))
            .pb(px(if wide { S4 } else { 0. }))
            .px(px(S12))
            .child(title)
            .child(body)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(FADE))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(surface.opacity(0.), 0.),
                        linear_color_stop(surface, 1.),
                    )),
            )
            .into_any_element()
    }

    // A line and its keys. One that can be tried answers the pointer like a
    // list row and runs on a click; `lit` is the arrow keys' line.
    fn render_line(
        &self,
        line: &'static Line,
        at: At,
        lit: bool,
        has_tab: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let shown = line.keys.shown();
        // A key taken away in keys.json leaves the line saying so, rather
        // than looking like a key that was forgotten.
        let no_key = || {
            div()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(NO_KEY)
        };
        let none = shown.is_empty().then(no_key);
        // The words' line, which the keys center on.
        let line_height = Type::Body.metrics().1;
        // A line's keys stay on one line at its right, a chip each, so they
        // read down the column; the words beside them wrap instead. Only
        // more keys than KEYS_MAX holds, from a keys.json, wrap onto a
        // second line rather than cover the words.
        let keys = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .justify_end()
            .max_w(relative(KEYS_MAX))
            .min_h(px(line_height))
            .items_center()
            .gap(px(S6));
        // Arrows under the same modifiers share one chip.
        let combos: Vec<&str> = shown.iter().map(String::as_str).collect();
        let keys = match arrows_chip(&combos, t) {
            Some(chip) => keys.child(chip),
            None => keys.children(shown.iter().map(|combo| {
                let steps: Vec<&str> = combo.split(" then ").collect();
                if combo == NO_KEY {
                    no_key().into_any_element()
                } else if steps.len() > 1 {
                    chord(&steps, t).into_any_element()
                } else {
                    keycap(combo, t).into_any_element()
                }
            })),
        }
        .children(none);
        // The words lead and the keys sit back: what a line does is what
        // the eye looks for, in the bright tone, and the chips are grey.
        let words = div()
            .flex_1()
            .min_w_0()
            .typ(Type::Body)
            .text_color(t.text_primary);
        // Laid out from the top, so a line whose words wrap keeps its keys
        // beside its first line; one line sits centered in ROW. A "There, …"
        // line goes on from the one above it, so it sits in under it, quieter.
        let under = line.goes_on();
        let words = words.when(under, |el| el.text_color(t.text_secondary));
        let el = div()
            .relative()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(S16))
            .min_h(px(ROW))
            .py(px((ROW - line_height) / 2.))
            .px(px(INSET_X))
            .when(under, |el| el.pl(px(INSET_X + S16)))
            .rounded(px(R_SM));
        if !line.tryable(has_tab) {
            return el
                .child(words.child(line.action))
                .child(keys)
                .into_any_element();
        }
        // Like a menu, the pointer moves the arrow keys' line, so only one
        // line is ever lit and enter runs the one you see.
        el.id(("key-line", at.0 * 100 + at.1))
            .when(lit, |el| lift(el, t))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                let query = this.help_query(cx);
                let Some(index) = this.help_tryable(cx).iter().position(|&a| a == at) else {
                    return;
                };
                if this.help_cursor != Some((query.clone(), index)) {
                    this.help_cursor = Some((query, index));
                    cx.notify();
                }
            }))
            .child(words.child(line.action))
            .child(keys)
            .on_click(cx.listener(move |this, _, window, cx| this.try_line(line, window, cx)))
            .into_any_element()
    }
}

// keys.json: where it is said, and read again.
impl Workspace {
    // The sheet's last word: the keys are yours, and where to change them.
    fn keys_file_line(&self, t: &Tokens) -> Div {
        let file = keys::file()
            .map(|file| tilde(&file, &self.kennel.home))
            .unwrap_or_else(|| keymap_file::FILE.to_string());
        div()
            .flex()
            .flex_col()
            .gap(px(S2))
            .px(px(INSET_X))
            .typ(Type::Small)
            .text_color(t.text_muted)
            .child("Keys are yours to change, in Settings › Keys or in")
            .child(
                div()
                    .typ(Type::Mono)
                    .text_color(t.text_secondary)
                    .child(file),
            )
    }

    // Reads keys.json again if it changed, and says what it did: which
    // actions have your keys now, and anything wrong in the file.
    pub(super) fn reread_keys(&mut self, cx: &mut Context<Workspace>) {
        let Some(reread) = keys::reread(cx) else {
            return;
        };
        // Only a few toasts show at once (toasts::MOST), and the mistakes
        // matter more than word that the file was read.
        if !reread.problems.iter().any(|p| p.error) {
            let file = keymap_file::FILE;
            let text = match reread.changed.as_slice() {
                [] => format!("{file} read. Every key is kennel's own"),
                changed if changed.len() <= 4 => {
                    format!("{file} read. Yours now: {}", changed.join(", "))
                }
                changed => format!(
                    "{file} read. Yours now: {} and {} more",
                    changed[..3].join(", "),
                    changed.len() - 3
                ),
            };
            self.done(text, cx);
        }
        self.say_key_problems(reread.problems, cx);
    }

    pub(super) fn say_key_problems(&mut self, problems: Vec<Problem>, cx: &mut Context<Workspace>) {
        for (error, text) in problem_toasts(&problems) {
            self.toast(text, error, cx);
        }
    }
}

// The toasts that tell what is wrong in keys.json, as (error, text), never
// more than the toasts that show at once, or the first would be gone as the
// last arrives: every warning in one, then the errors, the last counting
// any others. The errors come last so they are the newest: if another
// toast leaves only one slot, a newer toast sends the warning away first
// (toasts::pushed_out), and the user still learns the keys weren't
// applied.
fn problem_toasts(problems: &[Problem]) -> Vec<(bool, String)> {
    let (errors, warnings): (Vec<&Problem>, Vec<&Problem>) = problems.iter().partition(|p| p.error);
    let room = toasts::MOST - usize::from(!warnings.is_empty());
    let mut toasts: Vec<(bool, String)> = Vec::new();
    if let Some(first) = warnings.first() {
        let text = match warnings.len() {
            1 => first.text.clone(),
            2 => format!("{} (1 more note like it)", first.text),
            n => format!("{} ({} more notes like it)", first.text, n - 1),
        };
        toasts.push((false, text));
    }
    toasts.extend(errors.iter().take(room).map(|p| (true, p.text.clone())));
    let more = errors.len().saturating_sub(room);
    if let Some((true, last)) = toasts.last_mut()
        && more > 0
    {
        let mistakes = if more == 1 { "mistake" } else { "mistakes" };
        last.push_str(&format!(" (and {more} more {mistakes})"));
    }
    toasts
}

// Side by side the two columns share the width; stacked, each keeps its
// height and the list scrolls.
fn column(wide: bool) -> Div {
    let column = div().flex().flex_col().min_w_0();
    if wide {
        column.flex_1()
    } else {
        column.flex_none()
    }
}

// What the mouse does, a line each like the keys' lines, in their words'
// tone. They wrap where the column is narrow, and the line grows with them.
fn mouse_lines(lines: Vec<String>, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .child(section_label("Mouse", t))
        .children(lines.into_iter().map(|line| {
            div()
                .flex()
                .items_center()
                .min_h(px(ROW))
                .px(px(INSET_X))
                .typ(Type::Body)
                .text_color(t.text_secondary)
                .child(line)
        }))
}

// The filter's words, lowercase. A plus between keys reads as a space, so
// "alt+z" and "alt z" find the same line.
fn query_words(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .replace('+', " ")
        .split_whitespace()
        .map(String::from)
        .collect()
}

// What a line can be found by: its words and the names of its keys.
fn line_words(line: &Line) -> Vec<String> {
    let mut words = text_words(line.action);
    for combo in line.keys.shown().iter().filter(|combo| *combo != NO_KEY) {
        for step in combo.split(" then ") {
            words.extend(keys::label_words(step));
        }
    }
    words
}

fn text_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect()
}

// Every word typed starts one of the line's words, so "sl" finds sleep and
// "alt z" the lines on alt+z, but "z" alone does not find "lazy".
fn fits(query: &[String], words: &[String]) -> bool {
    query
        .iter()
        .all(|q| words.iter().any(|w| w.starts_with(q.as_str())))
}

#[cfg(test)]
mod tests {
    use super::{GROUPS, Keys, NOT_ON_THE_SHEET, fits, line_words, problem_toasts, query_words};
    use crate::keymap_file::Problem;
    use crate::platform::System;

    // Every line's keys, kennel's own, sit on one line beside its words in
    // the narrowest window that still shows two columns, with room to
    // spare under KEYS_MAX.
    #[test]
    fn lines_keep_their_keys_on_one_line() {
        use crate::ui::controls::{arrows_chip_width, chip_width};
        use crate::ui::style::{INSET_X, S6, S12, S16, S32};
        let sheet = super::TWO_COLUMNS - crate::ui::overlay::MARGIN;
        let column = (sheet - 2. * S12 - S32) / 2.;
        let room = (column - 2. * INSET_X - S16) * super::KEYS_MAX;
        for (_, lines) in GROUPS {
            for line in lines.iter() {
                let shown = line.keys.shown();
                let combos: Vec<&str> = shown.iter().map(String::as_str).collect();
                let gaps = shown.len().saturating_sub(1) as f32 * S6;
                let width = arrows_chip_width(&combos)
                    .unwrap_or_else(|| shown.iter().map(|k| chip_width(k)).sum::<f32>() + gaps);
                assert!(
                    width <= room,
                    "{}: {shown:?} is {width} px, past {room}",
                    line.action
                );
            }
        }
    }

    // A key nobody changes reads as the Mac writes keys there, as every
    // other line's do, and stays as it is elsewhere.
    #[test]
    fn no_fixed_key_is_written_raw_on_a_mac() {
        use super::fixed;
        for (_, lines) in GROUPS {
            for line in lines.iter() {
                let Keys::Fixed(texts) = line.keys else {
                    continue;
                };
                for text in texts {
                    let mac = fixed(text, System::Mac);
                    assert!(
                        !mac.contains('+') && !mac.contains("shift") && !mac.contains("ctrl"),
                        "{}: {text} reads {mac}",
                        line.action
                    );
                    let linux = fixed(text, System::Linux);
                    let key = crate::keys::Key::parse(text, System::Linux).is_ok();
                    if key || ["ctrl", "alt", "shift"].contains(text) {
                        assert!(
                            !linux.starts_with(|c: char| c.is_ascii_lowercase()),
                            "{linux}"
                        );
                    } else {
                        assert_eq!(linux, *text, "{}", line.action);
                    }
                }
            }
        }
        assert_eq!(fixed("shift+enter", System::Mac), "⇧↩");
        assert_eq!(fixed("shift+up", System::Mac), "⇧ Up");
        assert_eq!(fixed("shift+up", System::Linux), "Shift+Up");
        assert_eq!(fixed("ctrl", System::Linux), "Ctrl");
        assert_eq!(fixed("cmd", System::Windows), "Win");
        assert_eq!(fixed("delete", System::Mac), "⌫");
        assert_eq!(fixed("ctrl", System::Mac), "⌃");
        assert_eq!(fixed("agent:codex", System::Mac), "agent:codex");
        assert_eq!(fixed("1-9", System::Mac), "1-9");
    }

    // The daily keys come first, and worktrees, races and undo wait in a
    // group of their own.
    #[test]
    fn the_sheet_leads_with_the_daily_keys() {
        let tabs: Vec<&str> = GROUPS[0].1.iter().map(|line| line.action).collect();
        assert_eq!(
            &tabs[..4],
            [
                "New tab",
                "There, recent folders and sets, or the rest of a path",
                "There, what the tab runs",
                "Go to a tab or folder by name"
            ]
        );
        for later in ["race", "worktree", "Compare", "Who wrote", "Undo"] {
            assert!(!tabs.iter().any(|a| a.contains(later)), "{later}");
        }
        assert!(
            GROUPS
                .iter()
                .any(|(name, _)| *name == "Worktrees, races and undo")
        );
    }

    #[test]
    fn the_sheet_gives_the_macs_cmd_period_beside_esc() {
        assert_eq!(super::cancel_keys(System::Mac), ["⎋", "⌘."]);
        assert_eq!(super::cancel_keys(System::Linux), ["Esc"]);
        assert_eq!(super::cancel_keys(System::Windows), ["Esc"]);
    }

    #[test]
    fn the_sheet_says_how_ctrl_c_and_a_right_click_copy_on_windows() {
        let tip = super::console_tip(System::Windows).unwrap();
        assert!(tip.contains("ctrl+c") && tip.contains("right-click pastes"));
        assert_eq!(super::console_tip(System::Linux), None);
        assert_eq!(super::console_tip(System::Mac), None);
    }

    fn found(query: &str) -> Vec<&'static str> {
        let words = query_words(query);
        GROUPS
            .iter()
            .flat_map(|(_, lines)| lines.iter())
            .filter(|line| line.shows() && fits(&words, &line_words(line)))
            .map(|line| line.action)
            .collect()
    }

    #[test]
    fn the_filter_finds_words_and_keys() {
        assert_eq!(
            found("sleep"),
            [
                "Sleep the tab",
                "Wake a sleeping tab",
                "Sleep every idle tab but this one",
                "Hide or show sleeping tabs",
            ]
        );
        assert_eq!(
            found("alt z"),
            ["Sleep the tab", "Sleep every idle tab but this one"]
        );
        assert_eq!(found("alt+z"), found("alt z"));
        assert_eq!(found("ALT+SHIFT+Z"), ["Sleep every idle tab but this one"]);
        assert_eq!(
            found("folder"),
            [
                "There, recent folders and sets, or the rest of a path",
                "Go to a tab or folder by name",
                "Open the tab's folder in your editor",
                "New folder"
            ]
        );
        assert!(found("zzz").is_empty());
        // Nothing typed leaves every line but the two Linux has no key for.
        assert_eq!(found("  ").len(), 81);
        assert!(!found("word").contains(&"Back and forward a word"));
        assert_eq!(found("clear"), ["Clear the screen and scrollback"]);
        assert_eq!(found("stuck"), ["Reset a terminal a program left stuck"]);
    }

    // The sheet as it was written by hand before the keys came from
    // keys.rs: by default it reads the same.
    #[test]
    fn the_default_sheet_shows_the_keys_it_always_did() {
        let shown: Vec<(&str, Vec<String>)> = GROUPS
            .iter()
            .flat_map(|(_, lines)| lines.iter())
            .map(|line| (line.action, line.keys.shown()))
            .collect();
        let before: [(&str, &[&str]); 83] = [
            ("New tab", &["Alt+N"]),
            (
                "There, recent folders and sets, or the rest of a path",
                &["Tab"],
            ),
            ("There, what the tab runs", &["Up", "Down"]),
            ("Go to a tab or folder by name", &["Ctrl+Shift+K"]),
            ("Go to the tab that needs you", &["Alt+U"]),
            ("Next and previous tab", &["Alt+J", "Alt+K"]),
            (
                "Peek at the tab you were on before, until you let go",
                &["Alt+Shift+V"],
            ),
            ("Jump to a tab", &["Ctrl+1–9"]),
            ("Hold to see each tab's number", &["Ctrl"]),
            ("Sleep the tab", &["Alt+Z"]),
            ("Wake a sleeping tab", &["Enter"]),
            ("Sleep every idle tab but this one", &["Alt+Shift+Z"]),
            ("Close the tab", &["Alt+W"]),
            ("Reopen the tab you closed", &["Ctrl+Shift+T"]),
            ("Rename the tab", &["Alt+E"]),
            ("Note on the tab", &["Alt+Shift+E"]),
            ("Move the tab down and up", &["Alt+Shift+J", "Alt+Shift+K"]),
            ("Open a session", &["Alt+G"]),
            ("There, search inside the sessions and tabs", &["Tab"]),
            (
                "Filter sessions by agent, by where they ran",
                &["agent:codex", "in:api"],
            ),
            (
                "Filter sessions by account, by how recent",
                &["acct:work", "since:2d"],
            ),
            (
                "Filter sessions written in the last 2 minutes, cut off mid-turn",
                &["live", "cut"],
            ),
            ("Filter sessions that edited a file", &["file:src/x.rs"]),
            (
                "Every session, by project, by day or what it used",
                &["Alt+Shift+G"],
            ),
            (
                "Library: this project, agent, view, usage's days",
                &["Alt+F", "Alt+C", "Alt+D", "Alt+P"],
            ),
            (
                "Selected session: fork a claude one into a tab",
                &["Alt+Shift+B"],
            ),
            (
                "Selected session: copy its id, its file's path",
                &["Alt+Shift+C", "Alt+Shift+P"],
            ),
            ("Inbox: what finished, asked or exited", &["Alt+I"]),
            ("In the inbox: snooze the tab, mark all read", &["S", "R"]),
            (
                "Inbox and timeline: copy what the turn did as Markdown",
                &["M"],
            ),
            (
                "Snooze the tab: 30 min, 1 hour, until you open it, off",
                &["Alt+Shift+S"],
            ),
            ("Notify me when the tab prints some text", &["Alt+Shift+O"]),
            ("Send a message when the agent is free", &["Alt+A"]),
            (
                "There, send or queue it, and a new line",
                &["Enter", "Shift+Enter"],
            ),
            (
                "Type a saved prompt into the tab; a digit picks one",
                &["Alt+Shift+T"],
            ),
            (
                "Copy the agent's last answer, as it wrote it",
                &["Alt+Shift+A"],
            ),
            ("Open the tab's folder in your editor", &["Alt+Shift+D"]),
            ("New tab that starts on a task", &["Alt+N then Alt+T"]),
            ("New tab running another agent", &["Alt+N then Alt+M"]),
            (
                "Continue the session in another agent or account",
                &["Alt+Shift+N"],
            ),
            (
                "Switch this tab's account: continue on another, or a new tab there",
                &["Alt+Shift+L"],
            ),
            ("New folder", &["Ctrl+Shift+N"]),
            (
                "Split the pane, and pick a tab for the new one",
                &["Ctrl+Shift+\\"],
            ),
            ("Close the pane, its tab keeps running", &["Alt+Shift+W"]),
            (
                "Go to the pane left, right, above, below",
                &[
                    "Alt+Shift+Left",
                    "Alt+Shift+Right",
                    "Alt+Shift+Up",
                    "Alt+Shift+Down",
                ],
            ),
            ("Show only this pane, or every pane again", &["Alt+Shift+F"]),
            (
                "Workspaces: switch, make, rename, delete",
                &["Alt+Shift+Space"],
            ),
            (
                "Next and previous workspace",
                &["Alt+Shift+PgDn", "Alt+Shift+PgUp"],
            ),
            (
                "In the workspaces: go to one, new, rename, account",
                &["1-9", "N", "R", "A"],
            ),
            (
                "In the workspaces: reorder, delete",
                &["Shift+Up", "Shift+Down", "Delete"],
            ),
            ("Show or hide the sidebar", &["Alt+S"]),
            ("Full screen", &["Alt+Shift+Enter"]),
            ("Show or hide the mini window", &["Alt+Shift+M"]),
            ("Look at the tab's images", &["Alt+Shift+I"]),
            ("Between the images", &["Left", "Right"]),
            ("Hide or show sleeping tabs", &["Alt+Shift+H"]),
            (
                "Plan usage: Claude and Codex limits and each tab's share",
                &["Alt+L"],
            ),
            (
                "Terminal font bigger, smaller, reset",
                &["Ctrl+=", "Ctrl+-", "Ctrl+0"],
            ),
            (
                "Everything bigger, smaller, reset",
                &["Alt+=", "Alt+-", "Alt+0"],
            ),
            ("Scroll back", &["Shift+PgUp"]),
            ("Clear the screen and scrollback", &["Ctrl+Shift+L"]),
            ("Reset a terminal a program left stuck", &["Ctrl+Shift+R"]),
            ("Select all the terminal's text", &["Ctrl+Shift+A"]),
            ("To the line's start and end", &[]),
            ("Back and forward a word", &[]),
            ("Delete back to the line's start", &["Ctrl+Shift+Backspace"]),
            ("Find in the terminal", &["Ctrl+Shift+F"]),
            ("Older and newer match", &["Enter", "Shift+Enter"]),
            ("Match case and regex in find", &["Alt+C", "Alt+R"]),
            ("Label paths, links, hashes and ids to open", &["Alt+H"]),
            ("With a label's keys, copy instead of open", &["Shift"]),
            ("Before a label, ask who wrote that file", &["W"]),
            ("New tab in a Git worktree", &["Alt+N then Alt+B"]),
            (
                "Race one task across agents, each in its own worktree",
                &["Alt+N then Alt+R"],
            ),
            ("Compare a race's lanes", &["Alt+Shift+R"]),
            ("In a race: a lane's files, keep its work", &["Enter", "K"]),
            ("Who wrote a line, and ask that agent why", &["Alt+Shift+Y"]),
            (
                "Undo what an agent did, from the tab's timeline",
                &["Alt+Shift+U"],
            ),
            ("Settings", &["Ctrl+,"]),
            ("All keys", &["Alt+/"]),
            ("To the buttons, then tab between them", &["Ctrl+F6"]),
            ("Close a dialog, menu or sheet", &["Esc"]),
            ("Quit", &["Alt+Q", "Ctrl+Shift+Q"]),
        ];
        let before: Vec<(&str, Vec<String>)> = before
            .iter()
            .map(|(action, keys)| (*action, keys.iter().map(|k| k.to_string()).collect()))
            .collect();
        assert_eq!(shown, before);
    }

    // A new key in keys.rs lands on the sheet, or is left off on purpose.
    #[test]
    fn every_key_is_on_the_sheet() {
        let named: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, lines)| lines.iter())
            .flat_map(|line| match line.keys {
                Keys::Main(ids) => ids.to_vec(),
                Keys::Every(id) => vec![id],
                Keys::Then(a, b) => vec![a, b],
                Keys::Numbers | Keys::Fixed(_) | Keys::Cancel => Vec::new(),
            })
            .collect();
        for entry in crate::keys::ENTRIES {
            let on_sheet = named.contains(&entry.id)
                || NOT_ON_THE_SHEET.contains(&entry.id)
                || entry.id.starts_with("select-tab-");
            assert!(on_sheet, "{} is not on the key sheet", entry.id);
        }
    }

    #[test]
    fn lines_that_run_run_their_first_key() {
        let runs: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, lines)| lines.iter())
            .filter_map(|line| line.run())
            .map(|action| action.name())
            .collect();
        assert!(runs.contains(&"kennel::NewTab"));
        assert!(runs.contains(&"kennel::NextTab"));
        assert!(runs.contains(&"quicklook::LookAtImages"));
        assert!(!runs.contains(&"kennel::SleepTab"));
        assert!(!runs.contains(&"kennel::Quit"));
    }

    #[test]
    fn chords_are_found_by_either_key() {
        assert!(found("alt b").contains(&"New tab in a Git worktree"));
        assert!(found("ctrl ,").contains(&"Settings"));
    }

    fn keys_of(action: &str) -> Vec<String> {
        GROUPS
            .iter()
            .flat_map(|(_, lines)| lines.iter())
            .find(|line| line.action == action)
            .map(|line| line.keys.shown())
            .unwrap_or_default()
    }

    // One of a pair without a key says so in its place, so the other never
    // reads as if it did both; with neither, the line says it once.
    #[test]
    fn a_pair_missing_one_key_says_so_in_its_place() {
        crate::keys::set_for_test("prev-tab", &[]);
        assert_eq!(keys_of("Next and previous tab"), ["Alt+J", "No key"]);
        crate::keys::set_for_test("next-tab", &[]);
        assert!(keys_of("Next and previous tab").is_empty());
        // The placeholder is not a key to search by.
        crate::keys::set_for_test("next-tab", &["alt+j"]);
        assert!(!found("no").contains(&"Next and previous tab"));
        // Tab numbers pulled apart group into ranges.
        crate::keys::set_for_test("select-tab-3", &["alt+3"]);
        assert_eq!(keys_of("Jump to a tab"), ["Ctrl+1–2", "Alt+3", "Ctrl+4–9"]);
    }

    // Four errors and two warnings fit the three toasts that show at once,
    // the errors among them and newest, so they outlast the warning.
    #[test]
    fn mistakes_in_keys_json_fit_the_toasts_on_screen() {
        let problem = |error, text: &str| Problem {
            error,
            text: text.into(),
        };
        let toasts = problem_toasts(&[
            problem(false, "w1"),
            problem(true, "e1"),
            problem(true, "e2"),
            problem(false, "w2"),
            problem(true, "e3"),
            problem(true, "e4"),
        ]);
        assert_eq!(
            toasts,
            [
                (false, "w1 (1 more note like it)".to_string()),
                (true, "e1".to_string()),
                (true, "e2 (and 2 more mistakes)".to_string()),
            ]
        );
        let toasts = problem_toasts(&[problem(true, "e1"), problem(true, "e2")]);
        assert_eq!(toasts, [(true, "e1".into()), (true, "e2".into())]);
        let many: Vec<Problem> = (0..6).map(|n| problem(true, &format!("e{n}"))).collect();
        assert_eq!(problem_toasts(&many)[2].1, "e2 (and 3 more mistakes)");
        assert!(problem_toasts(&[]).is_empty());
    }

    fn tryable(has_tab: bool) -> Vec<&'static str> {
        GROUPS
            .iter()
            .flat_map(|(_, lines)| lines.iter())
            .filter(|line| line.tryable(has_tab))
            .map(|line| line.action)
            .collect()
    }

    #[test]
    fn lines_that_act_on_the_tab_wait_for_one() {
        let with = tryable(true);
        let without = tryable(false);
        assert!(with.contains(&"Rename the tab") && with.contains(&"Close the tab"));
        assert!(!without.contains(&"Rename the tab") && !without.contains(&"Close the tab"));
        assert!(without.contains(&"New tab") && without.contains(&"Settings"));
        // Sleeping a tab stops it at once, so it is never run from here.
        assert!(!with.contains(&"Sleep the tab"));
    }
}
