use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::{self, Agent, Program};
use kennel::folders::Place;
use kennel::git::{self, Checkout, Head};
use kennel::paths::{self, expand_home, tilde};
use kennel::platform;
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::text::fit;

use super::controls::{
    Kind, Size, Slide, action_tooltip, bare_input, button_sized, divider, icon, icon_button,
    input_frame, input_frame_failed, lift, popover_surface, ringed, section_label, slid,
    switch_row, tooltip, tooltip_delay, tooltip_keyed,
};
use super::forms::{dialog_body, dialog_button, dialog_footer, field_error, field_label};
use super::fx::SlideKey;
use super::hand_off::{HandOff, Places};
use super::marks;
use super::style::px;
use super::style::{
    DISABLED, FIELD_GAP, H_INPUT, H_INPUT_INNER, H_MENU_ITEM, H_SECTION, ICON_SM, R_SM, R_XS, S2,
    S4, S6, S8, Type, TypeExt,
};
use super::tabs::dialog_folder;
use super::theme::{self, Tokens, mono};
use super::workspace::{Overlay, Workspace};
use crate::actions::MoreAgents;
use crate::app::Kennel;
use crate::assets::USER;
use crate::keys;
use crate::names;
use crate::procs;

// Rows the folder list shows at once, and how many recent folders it offers.
const MATCH_ROWS: usize = 6;
const RECENT: usize = 5;

// The run choice is one row of four: claude, codex, a shell and one other
// agent, so the dialog keeps its height however many agents are installed.
// The rest are in "More agents". Four keeps a name like "opencode" whole
// beside its mark.
const PROGRAM_COLUMNS: usize = 4;
// The run choice's thumbs, taller than a segmented control's to hold a
// mark and a 14 px name with air round them.
const H_PROGRAM: f32 = 40.;
// Rows the "More agents" list shows at once, like the folder list, and the
// height of the row that opens it.
const MORE_ROWS: usize = 6;
const H_MORE: f32 = 32.;
// The spring the wake note grows and folds on (Fx::knob).
const WAKE_NOTE: &str = "wake-note";

pub struct NewTab {
    pub input: Entity<InputState>,
    pub program: Program,
    // The folder text the dialog opened with. Tab on it offers the folders
    // you were in lately instead of its subfolders.
    start: String,
    recent: Option<Vec<String>>,
    // Each is kept with the text it was made for, and shows only while the
    // input still holds that text: typing hides them without any bookkeeping.
    error: Option<(String, String)>,
    listed: Option<Listed>,
    selected: usize,
    // The programs whose command isn't on PATH, once looked up off the UI
    // thread; they can't be picked.
    missing: Vec<Program>,
    // The presets you haven't added whose command is on PATH, found in the
    // same look: every agent CLI you have shows up without any setup, and
    // opening one adds it to your agents.
    found: Vec<Agent>,
    checked: bool,
    // "in a new worktree": the tab starts in a new git worktree of the
    // folder, on a new branch named in `branch`.
    pub worktree: bool,
    pub branch: Entity<InputState>,
    // The checkout the folder text is in, kept with the text it was looked
    // up for. The lookup runs off the UI thread, one at a time, since on a
    // network mount every stat can wait; the last answer shows until the
    // next one is in.
    repo: Option<(String, Option<Repo>)>,
    looking: bool,
    // Tab's folder completion reads the folder typed off the UI thread for
    // the same reason; a second tab waits for the first answer.
    completing: bool,
    // What git or the branch check said, kept with the branch it was for.
    refused: Option<(String, String)>,
    // While git makes the worktree, enter does nothing more.
    making: bool,
    // What a new claude or codex session starts on (alt+t), if anything.
    pub task: Entity<InputState>,
    // The agent in the run choice's fourth tile: the one picked last, from
    // "More agents" or the last tab opened with one.
    pub fourth: Option<String>,
    // The "More agents" list while it is open.
    more: Option<More>,
    // "Continue in...": where the session goes on, and the brief that
    // takes the task field's place (ui/hand_off.rs).
    pub handoff: Option<HandOff>,
    // The project sets the recent list offers under its own heading, and
    // the one picked, by name, which opens in the folder instead of one
    // tab (ui/sets.rs).
    pub sets: Vec<SetOffer>,
    pub set: Option<String>,
    // The sidebar folder the tab goes in, once picked with "Change":
    // Some(None) is no folder. Until then it follows the folder text
    // (new_tab_place).
    place: Option<Option<String>>,
    // Where the tab goes once a worktree being made is ready: worked out
    // as enter was pressed, so a refusal leaves the dialog as it was.
    going: Option<String>,
    // "Race": the task in several lanes, each its own agent and worktree
    // (ui/race.rs). None is the dialog as it always was.
    pub race: Option<super::race::RaceForm>,
    // "More options" is open, showing the race switch. Racing keeps it
    // open, so the switch that turns the race off stays in sight.
    options: bool,
    // The account picked with the account row's "Change", for that agent;
    // none runs where the tab's folder, workspace or kennel's default
    // sends it (TabSpec::chosen_account).
    pub account: Option<(Provider, PathBuf)>,
    // The wake note's words while it shows or folds away, and whether the
    // dialog has been drawn, so the note is just there in the first frame
    // and only grows or folds when the program changes (wake_note).
    note: Option<String>,
    drawn: bool,
}

// A project set as the dialog lists it.
#[derive(Clone)]
pub struct SetOffer {
    pub name: String,
    // "3 tabs".
    pub tabs: String,
    // The folder it was saved from, while that is there.
    pub root: Option<String>,
    pub worktree: bool,
}

// The agents past the run choice's row: a filter field, which has the keys
// while the list is open, and the highlighted row.
#[derive(Clone)]
struct More {
    query: Entity<InputState>,
    selected: usize,
    // The filter the highlight was moved for; a new one starts at the top.
    seen: String,
}

// The folder list under the field: subfolders tab completed, or the recent
// folders, for the text it was made for.
#[derive(Clone)]
struct Listed {
    text: String,
    names: Vec<String>,
    recent: bool,
    // Under the recent folders, the sets; their rows come after the
    // folders' in the highlight's order.
    sets: Vec<SetOffer>,
}

impl Listed {
    fn len(&self) -> usize {
        self.names.len() + self.sets.len()
    }

    // The folder a row names, as typed: a recent folder whole, a subfolder
    // after the folder typed so far.
    fn folder(&self, name: &str) -> String {
        if self.recent {
            return name.to_string();
        }
        let parent = self.text.rfind('/').map_or("", |i| &self.text[..=i]);
        format!("{parent}{name}")
    }

    // What taking folder row `index` leaves in the field (take): a recent
    // folder whole, a subfolder with a slash for the next tab. None for a
    // set's row.
    fn taken(&self, index: usize) -> Option<String> {
        let next = self.folder(self.names.get(index)?);
        Some(if self.recent { next } else { next + "/" })
    }
}

// The folder text a tab made now would start in: the highlighted row's
// while enter would take it (enter_takes), else the text typed. The place
// line reads the folder from it, so it names the folder enter really gives
// the tab, which submit_new_tab works out once take() has put the same
// text in the field.
fn enter_text(listed: Option<&Listed>, selected: usize, in_field: bool, typed: String) -> String {
    match enter_takes(listed, selected, in_field) {
        EnterTakes::Folder => listed.and_then(|l| l.taken(selected)).unwrap_or(typed),
        EnterTakes::Typed | EnterTakes::Set => typed,
    }
}

// What enter takes from the folder list (see submit_new_tab).
#[derive(Debug, PartialEq)]
enum EnterTakes {
    // The folder as typed.
    Typed,
    // The highlighted folder: a recent one, or the subfolder, which take()
    // leaves as a whole path.
    Folder,
    // The highlighted set, and the dialog stays for the folder and the
    // worktree.
    Set,
}

// Only enter in the folder field takes the highlighted row. Enter
// elsewhere, like in a hand-off's brief, opens the folder as typed, never a
// folder or set the list happens to highlight.
fn enter_takes(listed: Option<&Listed>, selected: usize, in_field: bool) -> EnterTakes {
    match listed {
        Some(listed) if in_field && selected >= listed.names.len() => EnterTakes::Set,
        Some(_) if in_field => EnterTakes::Folder,
        _ => EnterTakes::Typed,
    }
}

// What the dialog shows about the folder's checkout.
struct Repo {
    // The clone, which new worktrees go beside.
    main: PathBuf,
    head: Option<Head>,
    // No worktrees for a submodule: see Checkout::is_submodule.
    submodule: bool,
}

impl Repo {
    fn find(dir: &Path) -> Option<Repo> {
        let checkout = Checkout::find(dir)?;
        Some(Repo {
            main: checkout.main(),
            head: checkout.head(),
            submodule: checkout.is_submodule(),
        })
    }
}

impl NewTab {
    pub fn new(start: &Path, home: &Path, window: &mut Window, cx: &mut App) -> NewTab {
        // The folder it opens on is looked up here, once, so the first frame
        // already has the switches a checkout shows and the dialog doesn't
        // grow under you. It is a tab's own folder, so on local disk;
        // folders typed later are looked up off the UI thread.
        let repo = Repo::find(start);
        let start = tilde(start, home);
        let repo = Some((start.clone(), repo));
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .placeholder("~/Coding/project")
                .default_value(start.clone());
            show_end(&mut input, cx);
            input
        });
        // A fresh name each time the dialog opens, from the clock.
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let branch = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Branch")
                .default_value(git::suggest_branch(seed))
        });
        NewTab {
            input,
            program: Program::Builtin(Provider::Claude),
            start,
            recent: None,
            error: None,
            listed: None,
            selected: 0,
            missing: Vec::new(),
            found: Vec::new(),
            checked: false,
            worktree: false,
            branch,
            repo,
            looking: false,
            completing: false,
            refused: None,
            making: false,
            task: super::task::input(window, cx),
            fourth: None,
            more: None,
            handoff: None,
            sets: Vec::new(),
            set: None,
            place: None,
            going: None,
            race: None,
            options: false,
            account: None,
            note: None,
            drawn: false,
        }
    }

    // A set picked from the list: the dialog opens it instead of one tab,
    // in the folder it was saved from when that is still there, and in a
    // new worktree when it was saved from one.
    fn pick_set(&mut self, offer: &SetOffer, window: &mut Window, cx: &mut App) {
        self.set = Some(offer.name.clone());
        if let Some(root) = &offer.root {
            self.set_text(root.clone(), window, cx);
        }
        if offer.worktree {
            self.worktree = true;
        }
    }

    // Back to opening one tab.
    pub fn clear_set(&mut self) {
        self.set = None;
    }

    // What git or the branch check said about the set's worktree.
    pub fn refuse(&mut self, branch: String, message: String) {
        self.making = false;
        self.refused = Some((branch, message));
    }

    #[cfg(debug_assertions)]
    pub fn pick_set_named(&mut self, name: &str, window: &mut Window, cx: &mut App) -> bool {
        let Some(offer) = self.sets.iter().find(|s| s.name == name).cloned() else {
            return false;
        };
        self.pick_set(&offer, window, cx);
        true
    }

    // "Continue in...": the dialog with the agent, the kennel folder that
    // gives it its account and the task filled in from `handoff`, starting
    // where the session worked. Nothing starts until you press enter.
    pub fn handing_off(
        cwd: &Path,
        home: &Path,
        handoff: HandOff,
        window: &mut Window,
        cx: &mut App,
    ) -> NewTab {
        let mut dialog = NewTab::new(cwd, home, window, cx);
        if let Some(target) = handoff.places.target() {
            dialog.program = Program::Builtin(target.provider);
        }
        dialog.handoff = Some(handoff);
        dialog
    }

    // What the tab will run. An agent takes the fourth tile.
    pub fn choose(&mut self, program: Program) {
        if let Program::Agent(name) = &program {
            self.fourth = Some(name.clone());
        }
        self.program = program;
    }

    pub fn top_row(&self, offered: &[Agent]) -> Vec<Program> {
        top_row(self.fourth.as_deref(), offered)
    }

    fn others<'a>(&self, offered: &'a [Agent]) -> Vec<&'a Agent> {
        others(self.fourth.as_deref(), offered)
    }

    // The others that the filter leaves.
    fn matching<'a>(&self, offered: &'a [Agent], cx: &App) -> Vec<&'a Agent> {
        self.left_by(self.more.as_ref(), offered, cx)
    }

    // The others that the filter of `more`, the open list's, leaves.
    fn left_by<'a>(&self, more: Option<&More>, offered: &'a [Agent], cx: &App) -> Vec<&'a Agent> {
        let query = more
            .map(|more| more.query.read(cx).value().to_string())
            .unwrap_or_default();
        self.others(offered)
            .into_iter()
            .filter(|a| matches_filter(a, &query))
            .collect()
    }

    // Whether "More agents" is open: while its filter has the keys. A click
    // anywhere that takes them, or esc, closes it.
    fn more_open(&self, window: &Window, cx: &App) -> bool {
        self.more
            .as_ref()
            .is_some_and(|more| more.query.focus_handle(cx).is_focused(window))
    }

    // "More agents" opens with its filter taking the keys, and the folder
    // list closes: one list at a time. Pressed again, it closes.
    pub fn toggle_more(&mut self, window: &mut Window, cx: &mut App) {
        if self.close_more(window, cx) {
            return;
        }
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Filter agents"));
        query.update(cx, |input, cx| input.focus(window, cx));
        self.listed = None;
        self.more = Some(More {
            query,
            selected: 0,
            seen: String::new(),
        });
    }

    // Closes "More agents" and gives the keys back to the folder field.
    // Returns whether it was open.
    pub fn close_more(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let open = self.more_open(window, cx);
        if self.more.take().is_some() && open {
            let focus = self.input.focus_handle(cx);
            window.focus(&focus, cx);
        }
        open
    }

    // Enter in "More agents": the highlighted agent becomes the fourth tile
    // and what the tab runs. Returns whether the list was open.
    pub fn take_more(&mut self, offered: &[Agent], window: &mut Window, cx: &mut App) -> bool {
        if !self.more_open(window, cx) {
            return false;
        }
        self.refilter_more(cx);
        let selected = self.more.as_ref().map_or(0, |more| more.selected);
        let picked = self
            .matching(offered, cx)
            .get(selected)
            .map(|a| Program::Agent(a.name.clone()))
            .filter(|program| !self.missing.contains(program));
        if let Some(program) = picked {
            self.choose(program);
        }
        self.close_more(window, cx)
    }

    // The keys that pick tabs one to four (ctrl+1 to ctrl+4) pick the run
    // choice's tiles; the agents in "More agents" have no number.
    pub fn pick_tile(
        &mut self,
        index: usize,
        offered: &[Agent],
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(program) = self.top_row(offered).into_iter().nth(index) else {
            return;
        };
        if !self.missing.contains(&program) {
            self.choose(program);
            self.close_more(window, cx);
        }
    }

    // The filter of "More agents", while it is open, for the demo steps.
    #[cfg(debug_assertions)]
    pub fn more_query(&self) -> Option<Entity<InputState>> {
        self.more.as_ref().map(|more| more.query.clone())
    }

    // A new filter puts the highlight back on the first row it leaves.
    fn refilter_more(&mut self, cx: &App) {
        if let Some(more) = &mut self.more {
            let text = more.query.read(cx).value().to_string();
            if text != more.seen {
                more.seen = text;
                more.selected = 0;
            }
        }
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn branch_text(&self, cx: &App) -> String {
        self.branch.read(cx).value().trim().to_string()
    }

    fn repo(&self) -> Option<&Repo> {
        self.repo.as_ref().and_then(|(_, repo)| repo.as_ref())
    }

    fn refused(&self, cx: &App) -> Option<&str> {
        let branch = self.branch_text(cx);
        self.refused
            .as_ref()
            .filter(|(refused, _)| *refused == branch)
            .map(|(_, message)| message.as_str())
    }

    // Recent folders are offered while the text is the one it opened with.
    fn offers_recent(&self, cx: &App) -> bool {
        let any = self.recent.as_ref().is_some_and(|r| !r.is_empty()) || !self.sets.is_empty();
        any && self.text(cx) == self.start
    }

    // Only inside a git checkout that isn't a submodule, unless it is
    // already on. Never handing a session on: the brief says the task goes
    // on in this folder, with the edits it left uncommitted, which a new
    // worktree doesn't have.
    fn can_worktree(&self) -> bool {
        self.handoff.is_none() && (self.worktree || self.repo().is_some_and(|repo| !repo.submodule))
    }

    // Whether the folder text is in a checkout a worktree can be made of.
    pub(super) fn in_repo(&self) -> bool {
        self.repo().is_some_and(|repo| !repo.submodule)
    }

    // The programs whose command isn't installed, once looked up.
    pub(super) fn missing(&self) -> &[Program] {
        &self.missing
    }

    pub(super) fn set_making(&mut self, making: bool) {
        self.making = making;
    }

    pub(super) fn text_now(&self, cx: &App) -> String {
        self.text(cx)
    }

    // On, the branch field takes the keys, its name selected so typing
    // replaces it; off, the folder field takes them back. A race always
    // makes worktrees, so it stays on while Race is.
    pub fn toggle_worktree(&mut self, window: &mut Window, cx: &mut App) {
        if !self.can_worktree() || self.race.is_some() {
            return;
        }
        self.worktree = !self.worktree;
        if self.worktree {
            self.focus_branch(window, cx);
        } else {
            let focus = self.input.focus_handle(cx);
            window.focus(&focus, cx);
        }
    }

    pub fn focus_branch(&self, window: &mut Window, cx: &mut App) {
        self.branch.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn listed(&self, cx: &App) -> Option<&Listed> {
        let text = self.text(cx);
        self.listed
            .as_ref()
            .filter(|listed| listed.text == text && listed.len() > 0)
    }

    // The folder text enter would start the tab in (enter_text).
    fn place_text(&self, window: &Window, cx: &App) -> String {
        let in_field = self.input.focus_handle(cx).is_focused(window);
        enter_text(self.listed(cx), self.selected, in_field, self.text(cx))
    }

    // Esc closes the folder list before it closes the dialog.
    pub fn close_list(&mut self, cx: &App) -> bool {
        let open = self.listed(cx).is_some();
        self.listed = None;
        open
    }

    fn error(&self, cx: &App) -> Option<&str> {
        let text = self.text(cx);
        self.error
            .as_ref()
            .filter(|(failed, _)| *failed == text)
            .map(|(_, message)| message.as_str())
    }

    // The agents the dialog offers: your agents, then the presets found on
    // PATH that you haven't added.
    pub fn offered(&self, agents: &[Agent]) -> Vec<Agent> {
        agents.iter().chain(&self.found).cloned().collect()
    }

    // A found preset this dialog would run, to add to your agents when the
    // tab opens; None for a built-in or an agent you have already.
    pub fn preset_to_add(&self) -> Option<&Agent> {
        let Program::Agent(name) = &self.program else {
            return None;
        };
        self.found.iter().find(|a| &a.name == name)
    }

    // Up and down move through the folder list or "More agents" while one
    // is open, and through the run choice's row otherwise, past the ones
    // that aren't installed.
    pub fn step(&mut self, step: isize, agents: &[Agent], cx: &App) {
        if let Some(count) = self.listed(cx).map(Listed::len) {
            self.selected = (self.selected as isize + step).clamp(0, count as isize - 1) as usize;
            return;
        }
        let offered = self.offered(agents);
        if self.more.is_some() {
            self.refilter_more(cx);
            let last = self.matching(&offered, cx).len().saturating_sub(1) as isize;
            if let Some(more) = &mut self.more {
                more.selected = (more.selected as isize + step).clamp(0, last) as usize;
            }
            return;
        }
        let all = self.top_row(&offered);
        let n = all.len() as isize;
        let mut at = all.iter().position(|p| *p == self.program).unwrap_or(0) as isize;
        for _ in 0..n {
            at = (at + step.signum()).rem_euclid(n);
            if !self.missing.contains(&all[at as usize]) {
                self.choose(all[at as usize].clone());
                return;
            }
        }
    }

    // Like a shell: the first tab completes as far as the folders agree and
    // lists them, the next takes the highlighted one. On the text the dialog
    // opened with, the first tab lists recent folders instead.
    // Tab reaches the branch and task fields, and the brief when handing
    // a session on, like any control. The folder field is the dialog's home
    // and a stop already (Workspace::open_overlay).
    pub fn make_tab_stops(&self, cx: &App) {
        let _ = self.branch.focus_handle(cx).tab_stop(true);
        let _ = self.task.focus_handle(cx).tab_stop(true);
        if let Some(handoff) = &self.handoff {
            let _ = handoff.brief.focus_handle(cx).tab_stop(true);
        }
    }

    // Whether tab is the field's own here (keyboard.rs, TabClaim): the
    // folder field completes, and the filter of "More agents" closes its
    // list back to the folder field. The branch, task and brief fields go
    // on to the next control like any other.
    pub fn completes_on_tab(&self, window: &Window, cx: &App) -> bool {
        self.more_open(window, cx) || self.input.focus_handle(cx).is_focused(window)
    }

    // What tab does in the dialog. Completing a folder from the disk is
    // left to Workspace::complete_folder: this gives the text to complete.
    pub fn complete(&mut self, window: &mut Window, cx: &mut App) -> Option<String> {
        // Tab in "More agents" goes back to the folder field.
        if self.close_more(window, cx) {
            return None;
        }
        if self.listed(cx).is_some() {
            self.take(self.selected, window, cx);
            return None;
        }
        let text = self.text(cx);
        if self.offers_recent(cx) {
            let names = self.recent.clone().unwrap_or_default();
            self.listed = Some(Listed {
                text,
                names,
                recent: true,
                sets: self.sets.clone(),
            });
            self.selected = 0;
            return None;
        }
        if self.completing {
            return None;
        }
        self.completing = true;
        Some(text)
    }

    // The disk's answer for `text`: the folder field completed as far as
    // the folders in it agree, and the ones it could still be listed. Not
    // when the field changed while the folder was read.
    pub fn completed(
        &mut self,
        text: String,
        (completed, names): (Option<String>, Vec<String>),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.completing = false;
        if self.text(cx) != text {
            return;
        }
        let sets = matching_sets(&self.sets, &text);
        let text = completed.unwrap_or(text);
        self.set_text(text.clone(), window, cx);
        self.listed = Some(Listed {
            text,
            names,
            recent: false,
            sets,
        });
        self.selected = 0;
    }

    // The list's row `index` goes into the field: a recent folder whole, a
    // subfolder after the folder typed so far, ready for the next tab.
    fn take(&mut self, index: usize, window: &mut Window, cx: &mut App) {
        let Some(listed) = self.listed.take() else {
            return;
        };
        if let Some(offer) = index
            .checked_sub(listed.names.len())
            .and_then(|i| listed.sets.get(i))
        {
            self.pick_set(offer, window, cx);
            return;
        }
        if let Some(next) = listed.taken(index) {
            self.set_text(next, window, cx);
        }
    }

    pub fn set_text(&self, text: String, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            show_end(input, cx);
        });
    }

    // Floats under the field, so the dialog keeps its height whatever it
    // lists. The rows are mono like the field; `used` says what each
    // folder already holds, a count in the sans.
    fn render_list(
        &self,
        listed: &Listed,
        used: impl Fn(&str) -> Option<String>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let first = self.selected.saturating_sub(MATCH_ROWS - 1);
        let rest = listed.len().saturating_sub(first + MATCH_ROWS);
        let folders = listed.names.len();
        let mut rows: Vec<AnyElement> = Vec::new();
        for i in (first..listed.len()).take(MATCH_ROWS) {
            let row = match listed.names.get(i) {
                Some(name) => Row {
                    index: i,
                    name,
                    recent: listed.recent,
                    set: false,
                    selected: i == self.selected,
                    used: used(&listed.folder(name)),
                },
                None => {
                    let offer = &listed.sets[i - folders];
                    // The sets' heading sits over the first of them.
                    if i == folders {
                        rows.push(section_label("Sets", t).pl(px(S6)).into_any_element());
                    }
                    Row {
                        index: i,
                        name: &offer.name,
                        recent: true,
                        set: true,
                        selected: i == self.selected,
                        used: Some(offer.tabs.clone()),
                    }
                }
            };
            rows.push(list_row(row, t, cx).into_any_element());
        }
        popover_surface(t)
            .w_full()
            // Over the dialog's own controls: they take no pointer under it.
            .occlude()
            .when(listed.recent && folders > 0, |el| {
                el.child(section_label("Recent", t).pl(px(S6)))
            })
            .children(rows)
            .when(rest > 0, |el| el.child(more_below(rest, t)))
    }
}

// The fourth tile's agent: the one picked last while it is still on offer,
// else the first one there is.
fn fourth_agent<'a>(picked: Option<&str>, offered: &'a [Agent]) -> Option<&'a Agent> {
    picked
        .and_then(|name| agents::find(offered, name))
        .or_else(|| offered.first())
}

// The run choice's row: the built-ins, and one agent if there is any. It
// never holds more, however many agents are on offer.
fn top_row(picked: Option<&str>, offered: &[Agent]) -> Vec<Program> {
    let fourth = fourth_agent(picked, offered).map(|a| Program::Agent(a.name.clone()));
    Program::all(&[]).into_iter().chain(fourth).collect()
}

// The agents in "More agents": every one on offer but the fourth tile's.
fn others<'a>(picked: Option<&str>, offered: &'a [Agent]) -> Vec<&'a Agent> {
    let fourth = fourth_agent(picked, offered).map(|a| a.name.as_str());
    offered
        .iter()
        .filter(|a| Some(a.name.as_str()) != fourth)
        .collect()
}

// Whether an agent's name or command has the filter in it, without case.
fn matches_filter(agent: &Agent, filter: &str) -> bool {
    let filter = filter.trim().to_lowercase();
    agent.name.to_lowercase().contains(&filter)
        || agent.command.to_lowercase().contains(&filter)
        || full_name(&agent.name).to_lowercase().contains(&filter)
}

// An agent's whole name, as "More Agents" lists it, while its name is
// still a preset's key; names::agent has the short one. A name you gave it
// is shown as you wrote it.
fn full_name(name: &str) -> &str {
    agents::brand(name).map_or(name, |brand| brand.full)
}

// The sets whose names have `text` in them, without case, listed under the
// folders tab completes, as "More agents" filters agents. A path is
// never a set's name, so text with a / or a ~ in it lists none.
fn matching_sets(sets: &[SetOffer], text: &str) -> Vec<SetOffer> {
    let filter = text.trim().to_lowercase();
    if filter.is_empty() || filter.contains(['/', '\\', '~']) {
        return Vec::new();
    }
    sets.iter()
        .filter(|s| s.name.to_lowercase().contains(&filter))
        .cloned()
        .collect()
}

// A path's last folder is the part being typed, so a long one scrolls to
// its end. The input clamps the offset to the text.
fn show_end(input: &mut InputState, cx: &mut Context<InputState>) {
    input.set_scroll_offset(point(px(-1e6), px(0.)), cx);
}

// One row of the folder list.
struct Row<'a> {
    index: usize,
    name: &'a str,
    recent: bool,
    // A project set's name, set like other names rather than a path.
    set: bool,
    selected: bool,
    // "2 tabs" or "5 sessions" already in the folder, or a set's tabs.
    used: Option<String>,
}

fn list_row(row: Row, t: &Tokens, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let Row {
        index,
        name,
        recent,
        set,
        selected,
        used,
    } = row;
    let text = if recent {
        name.to_string()
    } else {
        format!("{name}/")
    };
    // Like a menu, the pointer moves the highlight, so only one row is ever
    // lit and enter takes the one you see. The lit row is lifted out of the
    // list, as every list's chosen row is, and a press adds nothing to it.
    div()
        .id(("folder-row", index))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S8))
        .h(px(H_MENU_ITEM))
        .px(px(S6))
        .rounded(px(R_XS))
        .typ(if set { Type::Body } else { Type::Mono })
        .text_color(if selected {
            t.text_primary
        } else {
            t.text_secondary
        })
        .when(selected, |el| lift(el, t))
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay
                && dialog.selected != index
            {
                dialog.selected = index;
                cx.notify();
            }
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .child(text),
        )
        .children(used.map(|used| {
            div()
                .flex_none()
                .typ(Type::Caption)
                .text_color(t.text_muted)
                .child(used)
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.selected = index;
                dialog.take(index, window, cx);
                let focus = dialog.input.focus_handle(cx);
                window.focus(&focus, cx);
                cx.notify();
            }
        }))
}

impl Workspace {
    pub(super) fn submit_new_tab(
        &mut self,
        mut dialog: Box<NewTab>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if dialog.making {
            self.overlay = Some(Overlay::NewTab(dialog));
            return;
        }
        // Enter in "More agents" picks the agent and leaves the dialog open.
        let offered = dialog.offered(&self.kennel.agents);
        if dialog.take_more(&offered, window, cx) {
            self.overlay = Some(Overlay::NewTab(dialog));
            cx.notify();
            return;
        }
        let in_field = dialog.input.focus_handle(cx).is_focused(window);
        match enter_takes(dialog.listed(cx), dialog.selected, in_field) {
            EnterTakes::Typed => {}
            EnterTakes::Folder => dialog.take(dialog.selected, window, cx),
            EnterTakes::Set => {
                dialog.take(dialog.selected, window, cx);
                self.overlay = Some(Overlay::NewTab(dialog));
                cx.notify();
                return;
            }
        }
        let text = dialog.text(cx);
        let path = expand_home(text.trim(), &self.kennel.home);
        if path.is_dir()
            && let Some(name) = dialog.set.clone()
        {
            let path = platform::canonical(&path);
            self.submit_set(dialog, name, path, window, cx);
            return;
        }
        if path.is_dir() {
            // The folder the dialog says the tab goes in, worked out from
            // the same canonical path and, once take() has run, the same
            // text (place_line). Handing a session on, the workspace too,
            // whose variables can give the chosen agent its account.
            let path = dialog_path(&text, &self.kennel.home);
            let place = self.new_tab_place(&dialog, &path);
            if let Some(handoff) = &dialog.handoff {
                self.new_tab_space = handoff.places.space_for(&dialog.program);
                self.new_tab_account = handoff.places.pick_for(&dialog.program);
            }
            // The account picked in the dialog, for the agent it runs.
            if dialog.handoff.is_none() {
                self.new_tab_account = dialog.picked_account();
            }
            if dialog.race.is_some() {
                self.new_tab_account = None;
                self.submit_race(dialog, path, place, window, cx);
            } else if dialog.worktree {
                dialog.going = place;
                self.make_worktree(dialog, path, window, cx);
            } else {
                self.new_tab_folder = place;
                self.new_tab_exact = true;
                self.next_task = dialog.task_text(cx);
                // The tab the task came from no longer continues it at the
                // reset: the new tab has it now.
                let from = dialog.handoff.as_ref().and_then(|h| h.from_tab);
                if let Some(from) = from.filter(|_| self.next_task.is_some()) {
                    self.handed_on(from, cx);
                }
                self.adopt_preset(&dialog);
                self.remember_agent(&dialog);
                self.create(path, dialog.program.clone(), window, cx);
                self.dismiss();
            }
            return;
        }
        // Said under the field, which turns red until the text changes.
        let at = tilde(&path, &self.kennel.home);
        let message = if text.trim().is_empty() {
            "Type the folder to start in".to_string()
        } else if path.exists() {
            format!("{at} is a file, not a folder")
        } else {
            format!("No folder at {at}")
        };
        dialog.error = Some((text, message));
        self.overlay = Some(Overlay::NewTab(dialog));
        cx.notify();
    }

    // The sidebar folder a tab made from the dialog at `path` (from
    // dialog_path) goes in (tab_joins).
    fn new_tab_place(&self, dialog: &NewTab, path: &Path) -> Option<String> {
        tab_joins(
            &self.kennel,
            dialog.handoff.as_ref().map(|h| &h.places),
            &dialog.program,
            dialog.place.as_ref(),
            self.new_tab_folder.as_deref(),
            path,
        )
    }

    // Where the tab made now would go, from the text enter would open.
    pub(super) fn new_tab_place_now(
        &self,
        dialog: &NewTab,
        window: &Window,
        cx: &App,
    ) -> Option<String> {
        let path = dialog_path(&dialog.place_text(window, cx), &self.kennel.home);
        self.new_tab_place(dialog, &path)
    }

    // "Change" beside where the tab goes: the next folder of this
    // workspace, in the sidebar's order, then none, then round again.
    pub(super) fn next_new_tab_place(&mut self, window: &Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::NewTab(dialog)) = &self.overlay else {
            return;
        };
        let now = self.new_tab_place_now(dialog, window, cx);
        let ids: Vec<String> = super::menu::in_order(&self.kennel)
            .map(|f| self.kennel.folders[f].id.clone())
            .collect();
        let next = next_place(&ids, now.as_deref());
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
            dialog.place = Some(next);
        }
        cx.notify();
    }

    // Where the tab goes, said under the folder field so a tab never
    // joins a folder, and the account its variables set, unseen. Handing a
    // session on, the places list says it (hand_off.rs); a set opens its
    // own tabs.
    fn place_line(
        &self,
        dialog: &NewTab,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Div> {
        if self.kennel.folders.is_empty() || dialog.handoff.is_some() || dialog.set.is_some() {
            return None;
        }
        let place = self.new_tab_place_now(dialog, window, cx);
        let name = place
            .as_deref()
            .and_then(|id| self.kennel.folder(id))
            .map(|f| f.name.as_str());
        let change = button_sized("new-tab-place", "Change", Kind::Ghost, Size::Md, t)
            .mr(px(-S6))
            .on_click(cx.listener(|this, _, window, cx| this.next_new_tab_place(window, cx)));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(S8))
                .mt(px(S6))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(place_words(name)),
                )
                .child(change),
        )
    }

    // Runs `git worktree add` off the UI thread with the dialog left open,
    // and starts the tab in the new worktree once git is done. The tab starts
    // in the same subfolder it would have in the clone. A refusal shows under
    // the branch field.
    fn make_worktree(
        &mut self,
        mut dialog: Box<NewTab>,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let branch = dialog.branch_text(cx);
        let made = match Checkout::find(&dir) {
            None => Err(Checkout::NOT_A_REPO),
            Some(checkout) if checkout.is_submodule() => Err(Checkout::IN_SUBMODULE),
            Some(checkout) => git::check_branch(&branch).map(|()| checkout),
        };
        let checkout = match made {
            Ok(checkout) => checkout,
            Err(message) => {
                dialog.refused = Some((branch, message.to_string()));
                self.overlay = Some(Overlay::NewTab(dialog));
                cx.notify();
                return;
            }
        };
        let target = git::worktree_path(&checkout.main(), &branch);
        let inside = dir
            .strip_prefix(&checkout.top)
            .map(Path::to_path_buf)
            .unwrap_or_default();
        dialog.making = true;
        self.overlay = Some(Overlay::NewTab(dialog));
        cx.notify();
        let opened = self.opened;
        cx.spawn_in(window, async move |this, cx| {
            let (from, to, name) = (dir.clone(), target.clone(), branch.clone());
            let made = cx
                .background_spawn(async move { git::add_worktree(&from, &name, &to, "HEAD") })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Joining an empty path would leave a trailing slash.
                let start = Some(inside)
                    .filter(|inside| !inside.as_os_str().is_empty())
                    .map(|inside| target.join(inside))
                    .filter(|dir| dir.is_dir())
                    .unwrap_or(target);
                this.worktree_made(opened, made, start, branch, window, cx);
            });
        })
        .detach();
    }

    // Enter with a set picked: its tabs open in the folder, or in one new
    // worktree of it for them all, on the branch in the branch field. The
    // dialog stays open while git works (Workspace::open_set_in).
    fn submit_set(
        &mut self,
        mut dialog: Box<NewTab>,
        name: String,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if !dialog.worktree {
            self.open_set(&name, dir, window, cx);
            self.dismiss();
            return;
        }
        let branch = dialog.branch_text(cx);
        if let Err(message) = git::check_branch(&branch) {
            dialog.refuse(branch, message.to_string());
            self.overlay = Some(Overlay::NewTab(dialog));
            cx.notify();
            return;
        }
        dialog.making = true;
        self.overlay = Some(Overlay::NewTab(dialog));
        cx.notify();
        self.open_set_in(name, dir, branch, window, cx);
    }

    fn worktree_made(
        &mut self,
        opened: u64,
        made: Result<(), String>,
        start: PathBuf,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // The same dialog, still open: not closed, nor closed and opened again.
        let waiting = self.opened == opened && matches!(self.overlay, Some(Overlay::NewTab(_)));
        match (made, waiting) {
            (Ok(()), true) => {
                if let Some(Overlay::NewTab(dialog)) = self.overlay.take() {
                    self.new_tab_folder = dialog.going.clone();
                    self.new_tab_exact = true;
                    self.next_task = dialog.task_text(cx);
                    self.adopt_preset(&dialog);
                    self.remember_agent(&dialog);
                    self.create(start, dialog.program.clone(), window, cx);
                    self.dismiss();
                }
            }
            (Ok(()), false) => {
                let at = tilde(&start, &self.kennel.home);
                self.done(format!("Made worktree {at}"), cx);
            }
            (Err(message), true) => {
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
                    dialog.making = false;
                    dialog.refused = Some((branch, message));
                }
                cx.notify();
            }
            (Err(message), false) => self.toast(message, true, cx),
        }
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| this.set_folder(path, window, cx));
        })
        .detach();
    }

    fn set_folder(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Workspace>) {
        let text = tilde(&path, &self.kennel.home);
        if let Some(Overlay::NewTab(dialog)) = &self.overlay {
            let focus = dialog.input.focus_handle(cx);
            dialog.set_text(text, window, cx);
            window.focus(&focus, cx);
        }
    }

    // Tab in the new tab dialog. The folder typed is read off the UI
    // thread: a big folder, a network mount or a disk asleep can take a
    // while to list.
    pub(super) fn complete_new_tab(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return;
        };
        let Some(text) = dialog.complete(window, cx) else {
            return;
        };
        let home = self.kennel.home.clone();
        let opened = self.opened;
        cx.spawn_in(window, async move |this, cx| {
            let asked = text.clone();
            let found = cx
                .background_spawn(async move { paths::complete_dir(&asked, &home) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Not for a dialog closed, or closed and opened again.
                if this.opened != opened {
                    return;
                }
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                    dialog.completed(text, found, window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // Starts looking for the checkout the folder text is in when the text
    // has changed since the last answer and no lookup is running. A text
    // typed meanwhile gets its own lookup once this one is back.
    fn look_for_repo(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return;
        };
        let text = dialog.text(cx);
        if dialog.looking || dialog.repo.as_ref().is_some_and(|(seen, _)| *seen == text) {
            return;
        }
        dialog.looking = true;
        let dir = expand_home(text.trim(), &self.kennel.home);
        let opened = self.opened;
        cx.spawn(async move |this, cx| {
            let repo = cx.background_spawn(async move { Repo::find(&dir) }).await;
            let _ = this.update(cx, |this, cx| {
                // Not for a dialog closed, or closed and opened again.
                if this.opened != opened {
                    return;
                }
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                    dialog.looking = false;
                    dialog.repo = Some((text, repo));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // A tab is about to run a preset the dialog found but you never added:
    // add it to your agents first, as settings would, so the tab can start
    // and wake again after a restart, and you can edit it there later. If
    // agents.json can't be saved, the tab still tries to start and says why
    // it couldn't, as for any agent that has gone.
    fn adopt_preset(&mut self, dialog: &NewTab) {
        if let Some(preset) = dialog.preset_to_add().cloned()
            && let Err(err) = self.kennel.add_agent(preset)
        {
            eprintln!("kennel-desktop: couldn't add the agent: {err}");
        }
    }

    // The agent a tab is opening with takes the fourth tile the next time
    // the dialog opens, after a restart too.
    fn remember_agent(&mut self, dialog: &NewTab) {
        if let Program::Agent(name) = &dialog.program
            && self.prefs.last_agent.as_ref() != Some(name)
        {
            self.prefs.last_agent = Some(name.clone());
            self.save_prefs();
        }
    }

    // Once per dialog, off the UI thread: which programs' commands aren't
    // on PATH, and which of the presets you haven't added are. A shell is
    // always there. PATH is the one kennel runs with, which on a Mac opened
    // from the Dock is your login shell's (platform::env), so what is found
    // here is what a tab would find on every system.
    fn look_for_programs(&mut self, cx: &mut Context<Workspace>) {
        let presets: Vec<Agent> = agents::presets()
            .into_iter()
            .filter(|p| self.kennel.agent(&p.name).is_none())
            .collect();
        let offered: Vec<Agent> = self.kennel.agents.iter().chain(&presets).cloned().collect();
        let commands: Vec<(Program, String)> = Program::all(&offered)
            .into_iter()
            .filter_map(|program| {
                let command = match &program {
                    Program::Builtin(Provider::Shell) => return None,
                    Program::Builtin(provider) => provider.label().to_string(),
                    Program::Agent(name) => agents::find(&offered, name)?.command.clone(),
                };
                Some((program, command))
            })
            .collect();
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return;
        };
        if dialog.checked {
            return;
        }
        dialog.checked = true;
        let opened = self.opened;
        cx.spawn(async move |this, cx| {
            let missing = cx
                .background_spawn(async move {
                    // Read each time the dialog opens, so on Windows a
                    // program installed since kennel started is found.
                    let path = procs::tab_path();
                    commands
                        .into_iter()
                        .filter(|(_, command)| !procs::installed(command, path.as_deref()))
                        .map(|(program, _)| program)
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.opened != opened {
                    return;
                }
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                    // Presets you don't have aren't offered at all; the ones
                    // you do join the run choice after your own agents.
                    dialog.found = presets
                        .into_iter()
                        .filter(|p| !missing.contains(&Program::Agent(p.name.clone())))
                        .collect();
                    let mut missing = missing;
                    match &dialog.handoff {
                        // Handing a session on, each place was looked for on
                        // the PATH its own folder gives (ui/hand_off.rs), so
                        // its agent stays choosable here.
                        Some(handoff) => missing.retain(|p| {
                            !handoff
                                .places
                                .targets
                                .iter()
                                .any(|t| *p == Program::Builtin(t.provider))
                        }),
                        // A default program that isn't installed could only
                        // fail to start, so the first one that is takes its
                        // place.
                        None if missing.contains(&dialog.program) => {
                            let all = Program::all(&dialog.offered(&this.kennel.agents));
                            if let Some(there) = all.into_iter().find(|p| !missing.contains(p)) {
                                dialog.program = there;
                            }
                        }
                        None => {}
                    }
                    dialog.missing = missing;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // The folders of your tabs and of your sessions, newest first, without
    // the one the dialog starts in. A tab was last used when it last showed
    // a sign of life, or when its session was last written, if that is later.
    fn recent_folders(&self, start: &str) -> Vec<String> {
        let home = &self.kennel.home;
        let (now, clock) = (Instant::now(), SystemTime::now());
        let sessions = || self.sessions.iter().flatten();
        let tabs = self.kennel.tabs.iter().map(|tab| {
            let quiet = clock
                .checked_sub(now.saturating_duration_since(tab.quiet_since))
                .unwrap_or(UNIX_EPOCH);
            let written = tab
                .spec
                .session
                .as_ref()
                .and_then(|id| sessions().find(|s| s.id == *id))
                .map(|s| s.modified);
            (&tab.spec.cwd, written.map_or(quiet, |w| w.max(quiet)))
        });
        let mut dirs: Vec<(&PathBuf, SystemTime)> = tabs
            .chain(sessions().map(|s| (&s.cwd, s.modified)))
            .collect();
        dirs.sort_by_key(|(_, used)| Reverse(*used));
        let mut folders: Vec<String> = Vec::new();
        for (dir, _) in dirs {
            let text = tilde(dir, home);
            if text != start && !folders.contains(&text) {
                folders.push(text);
            }
            if folders.len() == RECENT {
                break;
            }
        }
        folders
    }

    pub(super) fn render_new_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let home = self.kennel.home.clone();
        self.look_for_repo(cx);
        self.look_for_programs(cx);
        self.race_follow_task(window, cx);
        self.look_for_base(cx);
        let recent = match &self.overlay {
            Some(Overlay::NewTab(dialog)) if dialog.recent.is_none() => {
                Some(self.recent_folders(&dialog.start))
            }
            _ => None,
        };
        let calm = self.calm(cx);
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return Empty.into_any_element();
        };
        if recent.is_some() {
            dialog.recent = recent;
        }
        // Something else took the keys: "More agents" has closed.
        if dialog.more.is_some() && !dialog.more_open(window, cx) {
            dialog.more = None;
        }
        dialog.refilter_more(cx);
        // A race turned on by its key shows its switch.
        if dialog.race.is_some() {
            dialog.options = true;
        }
        // The wake note for the program picked: its words are kept while it
        // folds away, so it closes on what it said.
        let words = wake_words(&dialog.program, &dialog.offered(&self.kennel.agents));
        if words.is_some() {
            dialog.note = words.clone();
        }
        let note = (self.fx).knob(WAKE_NOTE, words.is_some(), calm || !dialog.drawn);
        dialog.drawn = true;
        let knob = self.fx.knob("worktree", dialog.worktree, calm);
        let race_knob = self.fx.knob("race", dialog.race.is_some(), calm);
        let side_knob = (self.fx).knob(
            "race-side",
            dialog.race.as_ref().is_some_and(|r| r.side),
            calm,
        );
        let chosen = dialog
            .top_row(&dialog.offered(&self.kennel.agents))
            .iter()
            .position(|p| *p == dialog.program);
        let slide = self.slide(SlideKey::NewTabProgram, chosen, window, cx);
        let Some(Overlay::NewTab(dialog)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let focused = dialog.input.focus_handle(cx).is_focused(window);
        let error = dialog.error(cx);
        let sessions = self.sessions.as_deref().unwrap_or_default();
        let used = |text: &str| folder_use(&expand_home(text, &home), &self.kennel, sessions);
        // Either list is there in the frame it opens and gone in the one it
        // closes, as a menu is.
        let list = dialog
            .listed(cx)
            .map(|listed| dialog.render_list(listed, used, &t, cx));
        let browse = icon_button("browse", IconName::FolderOpen.path(), "Choose a folder", &t)
            .mr(px(-S6))
            .tooltip(tooltip("Choose a folder", None))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx)));
        let field = input_frame_failed(&t, focused, error.is_some())
            .font_family(mono())
            .child(div().flex_1().min_w_0().child(bare_input(
                &dialog.input,
                "Folder",
                Type::Body,
                H_INPUT_INNER,
            )))
            .child(browse);
        // What tab does in the field is on the key sheet, not spelled out
        // over it: keys live in tooltips, menus and All keys.
        let folder = div()
            .flex()
            .flex_col()
            .mt(px(FIELD_GAP))
            .child(field_label("Folder", &t))
            .child(div().relative().child(field).children(list.map(|list| {
                deferred(
                    div()
                        .absolute()
                        .top(px(H_INPUT + S4))
                        .left_0()
                        .right_0()
                        .child(list),
                )
            })))
            .children(error.map(|message| field_error(message.to_string(), &t)))
            .children(self.place_line(dialog, &t, window, cx));
        let offered = dialog.offered(&self.kennel.agents);
        let more = dialog
            .more
            .as_ref()
            .map(|more| dialog.render_more(more, &offered, &t, cx));
        let run = div()
            .flex()
            .flex_col()
            .mt(px(FIELD_GAP))
            .child(field_label("Run", &t))
            .child(self.programs(dialog, &offered, &slide, &t, cx))
            .child(
                div()
                    .relative()
                    .child(more_button(dialog, &offered, &t, cx))
                    .children(more.map(|list| {
                        deferred(
                            div()
                                .absolute()
                                .top(px(H_MORE + S4))
                                .left_0()
                                .right_0()
                                .child(list),
                        )
                    })),
            )
            .children(wake_note(dialog.note.as_deref(), note, &t))
            .children(self.account_note(dialog, &home, &t, window, cx));
        let targets = super::hand_off::targets_section(dialog, &t, cx);
        let task = super::task::section(dialog, &t, window, cx);
        // The worktree switch only in a checkout, and racing is behind
        // "More options" (Shown::of). Their keys work whatever shows.
        let shown = Shown::of(dialog);
        let worktree = shown
            .worktree
            .then(|| worktree_section(dialog, knob, &home, &t, window, cx));
        // Racing, the lanes take the run choice's place.
        let lanes = self.race_section(dialog, side_knob, &t, window, cx);
        let racing = lanes.is_some();
        let options = shown.options.then(|| options_button(dialog, &t, cx));
        let race_toggle = shown.race.then(|| race_toggle(dialog, race_knob, &t, cx));
        let submodule = submodule_note(dialog, &shown, &t);
        let title = match dialog.handoff {
            Some(_) => "Continue in a New Tab",
            None => "New Tab",
        };
        let picked = dialog
            .set
            .as_ref()
            .and_then(|name| dialog.sets.iter().find(|s| s.name == *name))
            .cloned();
        let open = match (&picked, &dialog.race) {
            (Some(_), _) => "Open Set",
            (None, Some(_)) => "Start the Race",
            (None, None) => "Open",
        };
        let set = picked.map(|offer| set_section(&offer, &t, cx));
        let one_tab = set.is_none();
        let footer = dialog_footer()
            .child(
                dialog_button("new-cancel", "Cancel", "esc", Kind::Ghost, &t)
                    .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))),
            )
            .child(
                dialog_button("new-create", open, "enter", Kind::Primary, &t).on_click(
                    cx.listener(|this, _, window, cx| {
                        if let Some(Overlay::NewTab(dialog)) = this.overlay.take() {
                            this.submit_new_tab(dialog, window, cx);
                        }
                    }),
                ),
            );
        // A picked set says what each tab runs and starts on itself.
        dialog_body(title, None, &t)
            .child(folder)
            .children(set)
            .when(one_tab && !racing, |el| el.child(run).children(targets))
            .children(lanes)
            .when(one_tab, |el| el.child(task))
            .child(
                // The switches as one group, a field's gap under the task.
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S4))
                    .mt(px(FIELD_GAP - S8))
                    .children(worktree)
                    .children(options)
                    .children(race_toggle)
                    .children(submodule),
            )
            .child(footer)
            .on_action(cx.listener(Self::focus_task))
            .on_action(cx.listener(Self::more_agents))
            .into_any_element()
    }

    // alt+m in the new tab dialog.
    pub(super) fn more_agents(
        &mut self,
        _: &MoreAgents,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay
            && !dialog.offered(&self.kennel.agents).is_empty()
        {
            dialog.toggle_more(window, cx);
            cx.notify();
        }
    }

    // Under the wake note, once claude or codex has more than one
    // account: which one the new tab will use, from the folder it goes in,
    // its workspace or kennel's default, or the one picked with "Change".
    // Handing a session on, the places list says it instead (hand_off.rs);
    // a set opens its own tabs with their own variables.
    fn account_note(
        &self,
        dialog: &NewTab,
        home: &Path,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Div> {
        let Program::Builtin(provider) = dialog.program else {
            return None;
        };
        if dialog.handoff.is_some() || dialog.set.is_some() {
            return None;
        }
        let folder = self.new_tab_place_now(dialog, window, cx);
        let place = Place {
            folder: folder.as_deref(),
            ..self.kennel.loose_here()
        };
        let label = match dialog.picked_account() {
            Some(dir) => self.kennel.labels().label(provider, &dir, None)?,
            None => self.kennel.account_label(place, provider)?,
        };
        let dir = tilde(&label.dir, home);
        let several = self.kennel.accounts_of(provider).len() > 1;
        let change = several.then(|| {
            button_sized("new-tab-account", "Change", Kind::Ghost, Size::Md, t)
                .mr(px(-S6))
                .on_click(cx.listener(|this, _, window, cx| this.next_new_tab_account(window, cx)))
        });
        Some(
            div()
                .mt(px(S6))
                .flex()
                .items_center()
                .gap(px(S6))
                .typ(Type::Prose)
                .text_color(t.text_muted)
                .child(icon(USER, ICON_SM, t.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(account_line(provider, &label.name, &dir)),
                )
                .children(change),
        )
    }

    // "Change" on the account row: the next account of the agent, round
    // again; the place's own clears the pick.
    pub(super) fn next_new_tab_account(&mut self, window: &Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::NewTab(dialog)) = &self.overlay else {
            return;
        };
        let Program::Builtin(provider) = dialog.program else {
            return;
        };
        let folder = self.new_tab_place_now(dialog, window, cx);
        let place = Place {
            folder: folder.as_deref(),
            ..self.kennel.loose_here()
        };
        let follows = self.kennel.roots(place).dir(provider).map(PathBuf::from);
        let now = dialog.picked_account().or_else(|| follows.clone());
        let dirs: Vec<PathBuf> = (self.kennel.accounts_of(provider).into_iter())
            .map(|o| o.dir)
            .collect();
        let next = next_account(&dirs, now.as_deref());
        let pick = next.filter(|d| Some(d) != follows.as_ref());
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
            dialog.account = pick.map(|d| (provider, d));
        }
        cx.notify();
    }

    // The run choice's row: the built-ins and one agent, in equal cells.
    fn programs(
        &self,
        dialog: &NewTab,
        agents: &[Agent],
        slide: &Slide,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let all = dialog.top_row(agents);
        let columns = all.len().min(PROGRAM_COLUMNS) as u16;
        let cells: Vec<Stateful<Div>> = all
            .iter()
            .enumerate()
            .map(|(i, program)| {
                let there = !dialog.missing.contains(program);
                program_thumb(i, program, *program == dialog.program, there, agents, t, cx)
            })
            .collect();
        // The segmented control's well and sliding thumb, in equal cells.
        let well = div().grid().grid_cols(columns);
        slid(well, cells, slide, t).gap(px(S2))
    }
}

// Under the run choice, words only where waking the chosen program's tab
// does something other than claude's and codex's: they and the agents that
// take an id from kennel wake into their exact session, which every tab is
// expected to, so that goes without saying. With nothing to say the line
// takes no room, and picking a program that has something to say grows it
// on the switches' spring, `shown` 0 to 1, as the dialog's height follows
// (and folds it away on the same spring).
fn wake_note(words: Option<&str>, shown: f32, t: &Tokens) -> Option<Div> {
    if shown <= 0. {
        return None;
    }
    let line = div()
        .pt(px(S8))
        .typ(Type::Prose)
        .text_color(t.text_muted)
        .child(words.unwrap_or_default().to_string());
    // Settled open it sizes to its words, which may wrap; on the way it is
    // cut to a share of its one line's height and fades with it.
    let (_, height, _) = Type::Prose.metrics();
    Some(match shown >= 1. {
        true => line,
        false => div()
            .h(px((S8 + height) * shown))
            .overflow_hidden()
            .opacity(shown)
            .child(line),
    })
}

fn wake_words(program: &Program, agents: &[Agent]) -> Option<String> {
    match program {
        Program::Builtin(Provider::Shell) => {
            Some("A shell starts fresh in the folder when its tab wakes".into())
        }
        Program::Builtin(_) => None,
        Program::Agent(name) => match agents::find(agents, name) {
            Some(agent) if agent.resume_with_id.is_some() => None,
            Some(agent) if agent.resume.is_some() => Some(format!(
                "{} continues its latest session in this folder when its tab wakes",
                names::agent(name)
            )),
            _ => Some(format!(
                "{} starts a new session each time its tab wakes",
                names::agent(name)
            )),
        },
    }
}

// The folder the dialog's text names, resolved the way a tab's folder is
// stored: links and `..` followed, so `/tmp` is `/private/tmp` on a Mac.
// What the dialog says and where the tab goes both start from it.
pub(super) fn dialog_path(text: &str, home: &Path) -> PathBuf {
    platform::canonical(&expand_home(text.trim(), home))
}

// The sidebar folder a tab made from the dialog at `path` goes in. Handing
// a session on (`handoff`), the folder whose variables give `program` its
// account, or none for kennel's own, whichever folder the active tab is in.
// Otherwise the one picked in the dialog, else the one whose + button
// opened it (or the tab's, for a worktree from its menu), else the one the
// path belongs with (tabs.rs, dialog_folder).
fn tab_joins(
    kennel: &Kennel,
    handoff: Option<&Places>,
    program: &Program,
    picked: Option<&Option<String>>,
    asked: Option<&str>,
    path: &Path,
) -> Option<String> {
    match handoff {
        Some(places) => places.folder_for(program),
        None => dialog_folder(kennel, picked, asked, path),
    }
}

// The place after `now` in "Change"'s round: each of `ids` in order, then
// none, then the first again.
fn next_place(ids: &[String], now: Option<&str>) -> Option<String> {
    let at = now.and_then(|now| ids.iter().position(|id| id == now));
    match at {
        Some(at) => ids.get(at + 1).cloned(),
        None => ids.first().cloned(),
    }
}

fn place_words(folder: Option<&str>) -> String {
    match folder {
        Some(folder) => format!("In the {} folder", fit(folder, 32)),
        None => "Not in a sidebar folder".to_string(),
    }
}

// The account after `now` in "Change"'s round, the first after the last.
fn next_account(dirs: &[PathBuf], now: Option<&Path>) -> Option<PathBuf> {
    let at = now.and_then(|n| dirs.iter().position(|d| d == n));
    let next = at.map_or(0, |i| (i + 1) % dirs.len().max(1));
    dirs.get(next).cloned()
}

// What the new tab dialog says about the account a new tab starts on.
fn account_line(provider: Provider, name: &str, dir: &str) -> String {
    format!(
        "{} will run on the {} account, in {dir}",
        provider.name(),
        fit(name, 24)
    )
}

// One of the run choice's segments: the segmented control's look at a
// taller size, with the program's mark, every one in the same weight as a
// segment's label. Its tooltip names the key that picks it (ctrl+1 for the
// first). One whose command isn't installed is at half strength, like any
// control that can't be used, and says why.
fn program_thumb(
    index: usize,
    program: &Program,
    chosen: bool,
    there: bool,
    agents: &[Agent],
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let (hover, lit) = (t.hover, t.text_primary);
    let color = if chosen && there {
        t.text_primary
    } else {
        t.text_muted
    };
    let label = names::agent(program.label()).to_string();
    let name = label.clone();
    let missing = format!("{label} isn't installed");
    let key = keys::first(&format!("select-tab-{}", index + 1));
    let picks = format!("Run {label}");
    let program = program.clone();
    div()
        .id(("program", index))
        .group("program")
        .flex()
        .min_w_0()
        .h(px(H_PROGRAM))
        .px(px(S8))
        .items_center()
        .justify_center()
        .gap(px(S8))
        .rounded(px(R_SM))
        .typ(Type::BodyStrong)
        .text_color(color)
        .child(marks::program(&program, agents, color, t))
        .child(div().min_w_0().truncate().child(label))
        .when(!there, |el| {
            el.opacity(DISABLED)
                .tooltip(tooltip(missing, None))
                .tooltip_show_delay(tooltip_delay())
        })
        .when_some(key.filter(|_| there), |el, key| {
            el.tooltip(tooltip_keyed(picks, key))
                .tooltip_show_delay(tooltip_delay())
        })
        .when(there && !chosen, |el| {
            el.hover(move |s| s.bg(hover).text_color(lit))
        })
        .when(there, |el| {
            let toggled = if chosen {
                Toggled::True
            } else {
                Toggled::False
            };
            ringed(el, Role::RadioButton, name, t)
                .aria_toggled(toggled)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                        dialog.choose(program.clone());
                        dialog.close_more(window, cx);
                        cx.notify();
                    }
                }))
        })
}

// The figure after "More agents": none at all for none, which would read as
// a list of nothing.
fn more_count(count: usize) -> Option<String> {
    (count > 0).then(|| count.to_string())
}

// "More agents" under the run choice, a quiet row like a menu's line, with
// how many there are after its words and its key in its tooltip. Open, it is
// lifted like any chosen row. Without other agents it stays at half
// strength, with no count, so the dialog keeps its height.
fn more_button(
    dialog: &NewTab,
    offered: &[Agent],
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let count = dialog.others(offered).len();
    let usable = count > 0;
    let open = dialog.more.is_some();
    let rest = if open {
        t.text_primary
    } else {
        t.text_secondary
    };
    let (hover, lit) = (t.hover, t.text_primary);
    let chevron = if open {
        IconName::ChevronUp
    } else {
        IconName::ChevronDown
    };
    let row = div()
        .id("more-agents")
        .group("more-agents")
        .flex()
        .items_center()
        .gap(px(S8))
        .mt(px(S6))
        .h(px(H_MORE))
        .px(px(S8))
        .rounded(px(R_SM))
        .typ(Type::Body)
        .text_color(rest)
        .when(open, |el| lift(el, t))
        .child(icon(chevron.path(), ICON_SM, rest).when(usable, |el| {
            el.group_hover("more-agents", |s| s.text_color(lit))
        }))
        .child("More Agents")
        // How many, as a quiet figure right after the words it counts.
        .child(
            div()
                .flex_1()
                .typ(Type::Body)
                .tabular_nums()
                .text_color(t.text_muted)
                .children(more_count(count)),
        );
    if !usable {
        return row
            .opacity(DISABLED)
            .tooltip(tooltip("No other agent CLI is on your PATH", None))
            .tooltip_show_delay(tooltip_delay());
    }
    ringed(row, Role::Button, "More Agents", t)
        .tooltip(action_tooltip("More agents", "more-agents"))
        .tooltip_show_delay(tooltip_delay())
        .aria_expanded(open)
        .when(!open, |el| el.hover(move |s| s.bg(hover).text_color(lit)))
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.toggle_more(window, cx);
                cx.notify();
            }
        }))
}

impl NewTab {
    // The account picked with "Change", while the dialog runs that agent.
    pub fn picked_account(&self) -> Option<PathBuf> {
        match (&self.account, &self.program) {
            (Some((p, dir)), Program::Builtin(q)) if p == q => Some(dir.clone()),
            _ => None,
        }
    }
}

impl NewTab {
    // The list under "More agents": its filter, then the agents it leaves,
    // each with its mark and what waking its tab does. Floats like the
    // folder list, so the dialog keeps its height.
    fn render_more(
        &self,
        more: &More,
        offered: &[Agent],
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let matching = self.left_by(Some(more), offered, cx);
        let first = more.selected.saturating_sub(MORE_ROWS - 1);
        let rest = matching.len().saturating_sub(first + MORE_ROWS);
        let rows = matching
            .iter()
            .enumerate()
            .skip(first)
            .take(MORE_ROWS)
            .map(|(i, agent)| {
                let program = Program::Agent(agent.name.clone());
                let there = !self.missing.contains(&program);
                more_row(i, agent, i == more.selected, there, offered, t, cx)
            });
        let filter = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(H_INPUT))
            .px(px(S6))
            .child(icon(IconName::Search.path(), ICON_SM, t.text_muted))
            .child(div().flex_1().min_w_0().child(bare_input(
                &more.query,
                "Filter agents",
                Type::Body,
                H_INPUT_INNER,
            )));
        let empty = matching.is_empty().then(|| {
            div()
                .flex()
                .items_center()
                .h(px(H_MENU_ITEM))
                .px(px(S6))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("No agent has that name")
        });
        popover_surface(t)
            .w_full()
            .occlude()
            .child(filter)
            .child(divider(false, t).mb(px(S4)))
            .children(empty)
            .children(rows)
            .when(rest > 0, |el| el.child(more_below(rest, t)))
    }
}

// One agent in "More agents": its mark and name, and on the right what
// waking its tab does. The pointer moves the highlight, as in the folder
// list; a click picks it.
fn more_row(
    index: usize,
    agent: &Agent,
    selected: bool,
    there: bool,
    offered: &[Agent],
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let program = Program::Agent(agent.name.clone());
    let color = if selected && there {
        t.text_primary
    } else {
        t.text_secondary
    };
    let note = if !there {
        "Isn't installed"
    } else if agent.resume_with_id.is_some() {
        "Wakes into its own session"
    } else if agent.resume.is_some() {
        "Continues its latest session"
    } else {
        "Starts fresh each time"
    };
    // Lit by the pointer as the folder list's rows are (folder_row).
    div()
        .id(("more-row", index))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S8))
        .h(px(H_MENU_ITEM))
        .px(px(S6))
        .rounded(px(R_XS))
        .typ(Type::Body)
        .text_color(color)
        .when(selected, |el| lift(el, t))
        // One that isn't installed is at half strength, like any control
        // that can't be used, and says so on the right.
        .when(!there, |el| el.opacity(DISABLED))
        .child(marks::program(&program, offered, color, t))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(full_name(&agent.name).to_string()),
        )
        .child(
            div()
                .flex_none()
                .typ(Type::Caption)
                .text_color(t.text_muted)
                .child(note),
        )
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay
                && let Some(more) = &mut dialog.more
                && more.selected != index
            {
                more.selected = index;
                cx.notify();
            }
        }))
        .when(there, |el| {
            el.on_click(cx.listener(move |this, _, window, cx| {
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                    dialog.choose(program.clone());
                    dialog.close_more(window, cx);
                    cx.notify();
                }
            }))
        })
}

// What a folder already holds: its tabs, or with none, the claude and codex
// sessions started there. Nothing for a folder with neither.
fn folder_use(dir: &Path, kennel: &Kennel, sessions: &[Session]) -> Option<String> {
    let tabs = kennel
        .tabs
        .iter()
        .filter(|t| platform::same_folder_text(&t.spec.cwd, dir))
        .count();
    let sessions = sessions
        .iter()
        .filter(|s| platform::same_folder_text(&s.cwd, dir))
        .count();
    match (tabs, sessions) {
        (0, 0) => None,
        (1, _) => Some("1 tab".into()),
        (0, 1) => Some("1 session".into()),
        (0, n) => Some(format!("{n} sessions")),
        (n, _) => Some(format!("{n} tabs")),
    }
}

// A picked set, in the run choice's place: its name and tabs, a button back
// to opening one tab, and what opening it does.
fn set_section(offer: &SetOffer, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
    let what = "Open one tab instead";
    let clear = icon_button("set-clear", IconName::Close.path(), what, t)
        .mr(px(-S6))
        .tooltip(tooltip(what, None))
        .tooltip_show_delay(tooltip_delay())
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.clear_set();
                cx.notify();
            }
        }));
    let row = input_frame(t, false)
        .gap(px(S8))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .typ(Type::Body)
                .text_color(t.text_primary)
                .child(offer.name.clone()),
        )
        .child(
            div()
                .flex_none()
                .typ(Type::Caption)
                .text_color(t.text_muted)
                .child(offer.tabs.clone()),
        )
        .child(clear);
    div()
        .flex()
        .flex_col()
        .mt(px(FIELD_GAP))
        .child(field_label("Set", t))
        .child(row)
        .child(
            div()
                .mt(px(S6))
                .typ(Type::Prose)
                .text_color(t.text_muted)
                .child(
                    "Its tabs open in a new sidebar folder named after it, each on a new session",
                ),
        )
}

// The line under a list that floats over the dialog, when it has more
// rows than it shows: how many, under a chevron, as tall as a section's
// label so the list ends in its rhythm.
fn more_below(rest: usize, t: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(S6))
        .h(px(H_SECTION))
        .px(px(S6))
        .typ(Type::Caption)
        .text_color(t.text_muted)
        .child(icon(IconName::ChevronDown.path(), ICON_SM, t.text_muted))
        .child(format!("{rest} more"))
}

// Which of the dialog's switches show. Each only where it can be used:
// a switch drawn greyed out asks for attention it can't repay. Racing is
// rare, so it waits behind "More options".
#[derive(Debug, PartialEq, Eq)]
struct Shown {
    worktree: bool,
    options: bool,
    race: bool,
}

impl Shown {
    fn of(dialog: &NewTab) -> Shown {
        Shown::when(Switches {
            handing_on: dialog.handoff.is_some(),
            set: dialog.set.is_some(),
            in_repo: dialog.in_repo(),
            worktree: dialog.worktree,
            racing: dialog.race.is_some(),
            options: dialog.options,
        })
    }

    fn when(s: Switches) -> Shown {
        // Handing a session on, the task goes on in its own folder, with
        // the edits it left: no worktree, no race. A set opens its own tabs.
        let worktree = !s.handing_on && (s.in_repo || s.worktree || s.racing);
        let race = !s.handing_on && !s.set && (s.in_repo || s.racing);
        Shown {
            worktree,
            options: race,
            race: race && (s.options || s.racing),
        }
    }
}

// In a submodule neither switch shows, which would look like the dialog
// forgot them, so a line says why in their place.
fn submodule_note(dialog: &NewTab, shown: &Shown, t: &Tokens) -> Option<Div> {
    let submodule = dialog.repo().is_some_and(|repo| repo.submodule);
    (submodule && dialog.handoff.is_none() && !shown.worktree).then(|| {
        div()
            .typ(Type::Prose)
            .text_color(t.text_muted)
            .child(Checkout::IN_SUBMODULE)
    })
}

// What Shown is worked out from.
struct Switches {
    handing_on: bool,
    set: bool,
    // In a checkout a worktree can be made of.
    in_repo: bool,
    // The worktree switch is on, as a set saved from one turns it on.
    worktree: bool,
    racing: bool,
    options: bool,
}

impl NewTab {
    // "More options" opens or closes; racing, it stays open.
    pub(super) fn toggle_options(&mut self) {
        if self.race.is_none() {
            self.options = !self.options;
        }
    }
}

// "More options" under the task, drawn as "More agents" is: a quiet row
// that opens to show the race switch. Racing, it stays open.
fn options_button(dialog: &NewTab, t: &Tokens, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let open = dialog.options;
    let rest = if open {
        t.text_primary
    } else {
        t.text_secondary
    };
    let (hover, lit) = (t.hover, t.text_primary);
    let chevron = if open {
        IconName::ChevronUp
    } else {
        IconName::ChevronDown
    };
    let row = div()
        .id("more-options")
        .group("more-options")
        .flex()
        .items_center()
        .gap(px(S8))
        .h(px(H_MORE))
        .px(px(S8))
        .rounded(px(R_SM))
        .typ(Type::Body)
        .text_color(rest)
        .child(
            icon(chevron.path(), ICON_SM, rest).group_hover("more-options", |s| s.text_color(lit)),
        )
        .child("More Options");
    ringed(row, Role::Button, "More Options", t)
        .aria_expanded(open)
        .hover(move |s| s.bg(hover).text_color(lit))
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.toggle_options();
                cx.notify();
            }
        }))
}

// "Race" as a switch with its key, under "More options": on, the task
// starts in two to four lanes (ui/race.rs). Shown only in a checkout.
fn race_toggle(dialog: &NewTab, knob: f32, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
    let on = dialog.race.is_some();
    let label = "Race the task across agents";
    let key = keys::first("toggle-race");
    let row = switch_row(
        "race-toggle",
        label,
        label,
        key.as_deref(),
        on,
        knob,
        true,
        t,
    )
    .on_click(cx.listener(|this, _, window, cx| {
        if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
            dialog.toggle_race(window, cx);
            cx.notify();
        }
        this.look_for_base(cx);
    }));
    div().child(row)
}

// "in a new worktree" as a switch with its key, and once it is on, the
// branch field and a line saying where the worktree goes, or why git said no.
// Shown only in a checkout, or while it is on (Shown).
fn worktree_section(
    dialog: &NewTab,
    knob: f32,
    home: &Path,
    t: &Tokens,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let on = dialog.worktree;
    // A race always makes worktrees: on, and not to be turned off.
    let racing = dialog.race.is_some();
    let usable = dialog.can_worktree() && !racing;
    let words = if racing {
        "In new worktrees, one per lane"
    } else {
        "In a new worktree"
    };
    let key = keys::first("toggle-worktree");
    let toggle = switch_row(
        "worktree-toggle",
        words,
        "In a new worktree",
        key.as_deref(),
        on,
        knob,
        usable,
        t,
    )
    // Racing, it is on for every lane: said in full, not grayed out.
    .when(racing, |el| el.text_color(t.text_primary));
    let toggle = if usable {
        toggle.on_click(cx.listener(|this, _, window, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.toggle_worktree(window, cx);
                cx.notify();
            }
        }))
    } else {
        // Shown and not usable only while racing.
        toggle
            .tooltip(tooltip(
                "A race starts every lane in a worktree of its own",
                None,
            ))
            .tooltip_show_delay(tooltip_delay())
    };
    let section = div().flex().flex_col().child(toggle);
    if !on {
        return section;
    }
    let focused = dialog.branch.focus_handle(cx).is_focused(window);
    let refused = dialog.refused(cx);
    let branch = dialog.branch_text(cx);
    let (note, bad) = match (refused, dialog.repo()) {
        (Some(message), _) => (message.to_string(), true),
        // The first lookup isn't back yet.
        (None, None) if dialog.repo.is_none() => (String::new(), false),
        (None, None) => (Checkout::NOT_A_REPO.into(), true),
        (None, Some(repo)) if repo.submodule => (Checkout::IN_SUBMODULE.into(), true),
        (None, Some(_)) if dialog.making && racing => {
            ("Git is making the worktrees…".into(), false)
        }
        (None, Some(_)) if dialog.making => ("Git is making the worktree…".into(), false),
        (None, Some(repo)) if racing => {
            let from = repo
                .head
                .as_ref()
                .map_or("HEAD".into(), |h| h.label().to_string());
            let beside = tilde(&repo.main, home);
            (
                format!("Each lane gets a branch from {from}, beside {beside}"),
                false,
            )
        }
        (None, Some(repo)) => {
            let from = repo
                .head
                .as_ref()
                .map_or("HEAD".into(), |h| h.label().to_string());
            let at = tilde(&git::worktree_path(&repo.main, &branch), home);
            (format!("A new branch from {from}, in {at}"), false)
        }
    };
    let field = input_frame_failed(t, focused, bad)
        .font_family(mono())
        .child(div().flex_1().min_w_0().child(bare_input(
            &dialog.branch,
            "Branch",
            Type::Body,
            H_INPUT_INNER,
        )));
    section.child(
        div()
            .flex()
            .flex_col()
            .mt(px(S8))
            .child(field_label(
                if racing { "Branch prefix" } else { "Branch" },
                t,
            ))
            .child(field)
            .child(
                div()
                    .mt(px(S6))
                    // Holds its line while the first lookup is out.
                    .min_h(px(Type::Small.metrics().1))
                    .typ(Type::Small)
                    .text_color(if bad { t.danger_text } else { t.text_muted })
                    .child(note),
            ),
    )
}

#[cfg(test)]
mod account_round {
    use super::next_account;
    use std::path::{Path, PathBuf};

    #[test]
    fn change_goes_round_the_accounts() {
        let dirs = [
            PathBuf::from("/a"),
            PathBuf::from("/b"),
            PathBuf::from("/c"),
        ];
        assert_eq!(
            next_account(&dirs, Some(Path::new("/a"))),
            Some("/b".into())
        );
        assert_eq!(
            next_account(&dirs, Some(Path::new("/c"))),
            Some("/a".into())
        );
        assert_eq!(next_account(&dirs, None), Some("/a".into()));
        assert_eq!(
            next_account(&dirs, Some(Path::new("/gone"))),
            Some("/a".into())
        );
        assert_eq!(next_account(&[], None), None);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{
        EnterTakes, Listed, Places, SetOffer, dialog_path, enter_takes, enter_text, matches_filter,
        matching_sets, more_count, next_place, others, place_words, tab_joins, top_row,
    };
    use super::{Shown, Switches, full_name, wake_words};

    #[test]
    fn the_worktree_shows_in_a_checkout_and_racing_behind_more_options() {
        let plain = Switches {
            handing_on: false,
            set: false,
            in_repo: false,
            worktree: false,
            racing: false,
            options: false,
        };
        let none = Shown {
            worktree: false,
            options: false,
            race: false,
        };
        // Outside a checkout neither can be used, so neither shows.
        assert_eq!(Shown::when(Switches { ..plain }), none);
        let repo = || Switches {
            in_repo: true,
            ..plain
        };
        assert_eq!(
            Shown::when(repo()),
            Shown {
                worktree: true,
                options: true,
                race: false,
            }
        );
        assert!(
            Shown::when(Switches {
                options: true,
                ..repo()
            })
            .race
        );
        // A race turned on by its key shows its switch, and its lanes'
        // worktree, wherever the folder text has gone.
        assert_eq!(
            Shown::when(Switches {
                racing: true,
                ..plain
            }),
            Shown {
                worktree: true,
                options: true,
                race: true,
            }
        );
        // On from a set saved in a worktree, the switch stays to turn off.
        assert!(
            Shown::when(Switches {
                worktree: true,
                ..plain
            })
            .worktree
        );
        // A set opens its own tabs: no race. Handing a session on: neither.
        let set = Shown::when(Switches {
            set: true,
            options: true,
            ..repo()
        });
        assert!(set.worktree && !set.options && !set.race);
        assert_eq!(
            Shown::when(Switches {
                handing_on: true,
                options: true,
                ..repo()
            }),
            none
        );
    }

    #[test]
    fn only_a_tab_that_wakes_differently_says_how() {
        use kennel::agents::{Agent, Program};
        use kennel::provider::Provider;
        assert_eq!(wake_words(&Program::Builtin(Provider::Claude), &[]), None);
        assert_eq!(wake_words(&Program::Builtin(Provider::Codex), &[]), None);
        assert!(wake_words(&Program::Builtin(Provider::Shell), &[]).is_some());
        let agent = |name: &str, resume: Option<&str>, with_id: Option<&str>| Agent {
            name: name.into(),
            command: name.into(),
            resume: resume.map(Into::into),
            resume_with_id: with_id.map(Into::into),
            ..Agent::default()
        };
        let agents = [
            agent("exact", None, Some("exact --resume {id}")),
            agent("latest", Some("latest --continue"), None),
            agent("fresh", None, None),
        ];
        let words = |name: &str| wake_words(&Program::Agent(name.into()), &agents);
        assert_eq!(words("exact"), None);
        assert_eq!(
            words("latest").as_deref(),
            Some("latest continues its latest session in this folder when its tab wakes")
        );
        assert_eq!(
            words("fresh").as_deref(),
            Some("fresh starts a new session each time its tab wakes")
        );
    }

    #[test]
    fn more_agents_shows_no_count_when_there_are_none() {
        assert_eq!(more_count(0), None);
        assert_eq!(more_count(1), Some("1".into()));
        assert_eq!(more_count(12), Some("12".into()));
    }
    use crate::app::Kennel;
    use kennel::agents::{self, Agent, Program};
    use kennel::platform;
    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    #[test]
    fn change_goes_round_the_folders_then_none() {
        let ids = vec!["a".to_string(), "b".to_string()];
        assert_eq!(next_place(&ids, None), Some("a".into()));
        assert_eq!(next_place(&ids, Some("a")), Some("b".into()));
        assert_eq!(next_place(&ids, Some("b")), None);
        // A folder of another workspace, or one gone, starts the round.
        assert_eq!(next_place(&ids, Some("elsewhere")), Some("a".into()));
        assert_eq!(next_place(&[], None), None);
        assert_eq!(place_words(Some("Acme")), "In the Acme folder");
        assert_eq!(place_words(None), "Not in a sidebar folder");
    }

    // With the folder list open in the field, enter opens the highlighted
    // row, so the line and the tab go by that row's folder, not the text
    // typed: typing `clients/glo` with globex lit puts the tab in Globex,
    // and `clients/acme` with acme-archive lit puts it in no folder, as
    // the active Acme folder sets an account.
    #[test]
    fn the_line_names_the_folder_enter_gives_the_tab() {
        let tmp = tempfile::tempdir().unwrap();
        let clients = tmp.path().join("clients");
        for name in ["acme", "acme-archive", "globex"] {
            std::fs::create_dir_all(clients.join(name)).unwrap();
        }
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let mut folder_with_tab = |name: &str, dir: &str| {
            let folder = k.new_folder(name);
            let spec: TabSpec = serde_json::from_value(serde_json::json!({
                "cwd": platform::canonical(&clients.join(dir)),
                "provider": "claude",
                "folder": folder,
            }))
            .unwrap();
            k.insert(spec, None);
            folder
        };
        let globex = folder_with_tab("Globex", "globex");
        let acme = folder_with_tab("Acme", "acme");
        // Acme, the active tab's, sets an account, so a path elsewhere
        // doesn't join it (tabs::folder_for_path).
        let env = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-acme".to_string(),
        )];
        k.set_folder_env(&acme, env.into_iter().collect());
        let claude = Program::Builtin(Provider::Claude);
        let joins = |text: &str| {
            let path = dialog_path(text, &k.home);
            tab_joins(&k, None, &claude, None, None, &path)
        };
        let listing = |text: &str, name: &str| Listed {
            text: text.to_string(),
            names: vec![name.into()],
            recent: false,
            sets: Vec::new(),
        };
        let at = |name: &str| format!("{}/{name}", clients.display());

        let glo = listing(&at("glo"), "globex");
        let going = enter_text(Some(&glo), 0, true, at("glo"));
        assert_eq!(going, at("globex/"));
        assert_eq!(joins(&going), Some(globex.clone()));
        assert_eq!(joins(&at("glo")), None);
        // Enter elsewhere opens the text typed, and the line says so.
        assert_eq!(enter_text(Some(&glo), 0, false, at("glo")), at("glo"));

        let archive = listing(&at("acme"), "acme-archive");
        let going = enter_text(Some(&archive), 0, true, at("acme"));
        assert_eq!(joins(&going), None);
        assert_eq!(joins(&at("acme")), Some(acme));
        // A path typed through `..` is the folder it names.
        assert_eq!(joins(&at("globex/../acme")), joins(&at("acme")));
        assert_eq!(enter_text(None, 0, true, at("acme")), at("acme"));

        // Handing a session on goes by the places, not the path.
        let places = Places {
            own: Some(globex.clone()),
            ..Places::default()
        };
        let path = dialog_path(&at("acme"), &k.home);
        assert_eq!(
            tab_joins(&k, Some(&places), &claude, None, None, &path),
            Some(globex)
        );
    }

    #[test]
    fn enter_in_a_hand_offs_brief_opens_neither_the_highlighted_folder_nor_set() {
        let listed = Listed {
            text: String::new(),
            names: vec!["~/api".into(), "~/site".into()],
            recent: true,
            sets: vec![SetOffer {
                name: "API and tests".into(),
                tabs: "3 tabs".into(),
                root: None,
                worktree: false,
            }],
        };
        // In the brief: the folder as typed, whatever is highlighted.
        assert_eq!(enter_takes(Some(&listed), 1, false), EnterTakes::Typed);
        assert_eq!(enter_takes(Some(&listed), 2, false), EnterTakes::Typed);
        // In the folder field: the highlighted folder, or the set.
        assert_eq!(enter_takes(Some(&listed), 1, true), EnterTakes::Folder);
        assert_eq!(enter_takes(Some(&listed), 2, true), EnterTakes::Set);
        // With no list open, the folder as typed.
        assert_eq!(enter_takes(None, 0, true), EnterTakes::Typed);
    }

    #[test]
    fn typing_part_of_a_sets_name_lists_it_and_a_path_lists_none() {
        let offer = |name: &str| SetOffer {
            name: name.into(),
            tabs: "3 tabs".into(),
            root: None,
            worktree: false,
        };
        let sets = [offer("API and tests"), offer("site")];
        let names = |text: &str| -> Vec<String> {
            matching_sets(&sets, text)
                .into_iter()
                .map(|s| s.name)
                .collect()
        };
        assert_eq!(names("api"), ["API and tests"]);
        assert_eq!(names(" TESTS "), ["API and tests"]);
        assert!(names("~/api").is_empty());
        assert!(names("work/site").is_empty());
        assert!(names("  ").is_empty());
    }

    // Every preset kennel knows, as if all were on PATH, and one more of
    // your own: more agents than the dialog ever had room for.
    fn thirty_one() -> Vec<Agent> {
        let mut offered = agents::presets();
        offered.push(Agent {
            name: "mine".into(),
            command: "my-cli --fast".into(),
            ..Agent::default()
        });
        offered
    }

    fn names(row: &[Program]) -> Vec<&str> {
        row.iter().map(Program::label).collect()
    }

    #[test]
    fn the_row_holds_four_however_many_agents_there_are() {
        let offered = thirty_one();
        assert!(offered.len() >= 30);
        let row = top_row(None, &offered);
        assert_eq!(names(&row), ["claude", "codex", "shell", "opencode"]);
        assert_eq!(others(None, &offered).len(), offered.len() - 1);
        // The agent picked last takes the fourth tile and leaves the list.
        let row = top_row(Some("aider"), &offered);
        assert_eq!(row[3], Program::Agent("aider".into()));
        let rest = others(Some("aider"), &offered);
        assert!(rest.iter().all(|a| a.name != "aider"));
        assert!(rest.iter().any(|a| a.name == "opencode"));
        assert_eq!(rest.len(), offered.len() - 1);
    }

    #[test]
    fn a_gone_agent_gives_the_fourth_tile_to_the_first_there_is() {
        let offered = thirty_one();
        assert_eq!(top_row(Some("removed"), &offered)[3].label(), "opencode");
        // With no agents at all the row is the three built-ins, and there
        // is nothing more.
        let row = top_row(Some("aider"), &[]);
        assert_eq!(
            row,
            Provider::ALL.map(Program::Builtin).to_vec(),
            "{:?}",
            names(&row)
        );
        assert!(others(Some("aider"), &[]).is_empty());
    }

    #[test]
    fn the_filter_finds_names_brands_and_commands_without_case() {
        let offered = thirty_one();
        let found = |filter: &str| -> Vec<String> {
            offered
                .iter()
                .filter(|a| matches_filter(a, filter))
                .map(|a| a.name.clone())
                .collect()
        };
        assert_eq!(found("GEM"), ["gemini"]);
        // cursor's command is `agent`; rovodev's is `acli rovodev run`.
        assert!(found("agent").contains(&"cursor".to_string()));
        assert_eq!(found(" acli "), ["rovodev"]);
        assert_eq!(found("FAST"), ["mine"]);
        // The names the list shows find them too.
        assert_eq!(found("github copilot"), ["copilot"]);
        assert_eq!(found("").len(), offered.len());
        assert!(found("nothing-has-this").is_empty());
    }

    #[test]
    fn the_run_choice_names_an_agent_short_and_more_agents_names_it_whole() {
        assert_eq!(crate::names::agent("copilot"), "Copilot");
        assert_eq!(full_name("copilot"), "GitHub Copilot CLI");
        assert_eq!(full_name("opencode"), "OpenCode");
        // A name you gave an agent is shown as you wrote it.
        assert_eq!(full_name("mine"), "mine");
    }
}
