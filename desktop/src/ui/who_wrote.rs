use std::cmp::Reverse;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::edits::{Cache, Confidence, Gone, Index, Progress};
use kennel::git::Checkout;
use kennel::launch::Roots;
use kennel::paths::{expand_home, tilde};
use kennel::platform;
use kennel::text::{age, fit, mask_secrets};

use super::controls::{
    Kind, Named, Size, Tone, badge, button_sized, divider, empty_state, icon, icon_button, lift,
    middle, progress, quoted, ringed, section_label, start, tooltip, tooltip_delay, tooltip_keyed,
};
use super::marks;
use super::overlay::{
    LIST_PAD, MARK, MARK_GAP, emphasized, modal_width, palette_footer, search_row, sheet_height,
};
use super::style::px;
use super::style::text_width;
use super::style::{
    H_ICON_BUTTON, H_LIST_ROW, H_SEARCH, ICON_LG, ICON_SM, INSET_X, R_BAR, R_LG, R_SM, S2, S4, S6,
    S8, S12, S16, Type, TypeExt, W_EMPTY_LINE, W_SHEET,
};
use super::switcher::{fuzzy, fuzzy_marks};
use super::theme::{self, MONO_AVG, Tokens};
use super::toasts::{Act, Note};
use super::who_commits::Commits;
use super::workspace::{Overlay, Workspace};
use crate::app::{Kennel, Tab};
use crate::doorbell::Resume;
use crate::keys;
use crate::why;

// "Who wrote this?": a file of the open tab's project, found by typing a
// few letters of its path (or a path:line pasted or dropped on it), shown
// line by line grouped by the session that wrote each run of lines, from
// the Claude and Codex transcripts on this machine (kennel::edits). Picking
// a group opens that session in a tab, and offers to type the question.
// Transcripts are read off the UI thread; what they said stays in memory
// (Workspace::who_cache) so the next lookup reads only what changed.

// The page's width; its height and where it sits are every sheet's
// (overlay.rs, sheet_height).
pub(super) const WIDTH: f32 = W_SHEET;
// One line of the file, and the two lines over each group.
const ROW: f32 = 22.;
const FILE_ROW: f32 = H_LIST_ROW;
// The sessions that worked on the file, beside the lines.
const SIDE: f32 = 260.;
// The line numbers' column, and the line down the left of a group.
const GUTTER: f32 = 52.;
const EDGE: f32 = S2;
// Files the finder lists at once, and reads from a project at most; its
// list is this many rows tall, fewest and most, and scrolls past that.
const SHOWN: usize = 200;
const LISTED_FEW: usize = 6;
const LISTED_MOST: usize = 12;
const FILES_MOST: usize = 50_000;
// A file bigger than this is not read line by line.
const FILE_BYTES: u64 = 4 * 1024 * 1024;
// Characters of a prompt on its line.
const PROMPT: usize = 160;
// What sessions took out, shown beside the lines at most, and the
// characters of the first line of each.
const REMOVED_SHOWN: usize = 20;
const REMOVED_CHARS: usize = 36;
// A word found in a file's name counts this much more than in its folders.
const NAME_BONUS: i32 = 4;
// A tab woken for the question gets this long after its first output, so
// the agent's own prompt is up before the question is typed into it.
const ASK_AFTER: Duration = Duration::from_millis(1500);

// A file of the project, by its path inside it.
#[derive(Clone, Debug)]
pub struct Listed {
    rel: String,
    modified: Option<SystemTime>,
}

// The session behind a group of lines: enough to open it, and to say when
// and what you had asked it.
#[derive(Clone, Debug)]
pub struct Who {
    resume: Resume,
    at: i64,
    prompt: Option<String>,
}

// Lines in a row from one session and prompt, counted from 1.
#[derive(Clone, Debug)]
struct Group {
    start: usize,
    end: usize,
    // None for lines no session kennel can see wrote, and for text several
    // sessions wrote, which kennel won't guess between.
    who: Option<Who>,
    confidence: Confidence,
    several: bool,
    // Placed by a diff that ran out of time (edits::Origin).
    rough: bool,
    // Written by a session kennel can't fully read: why, in its place.
    unread: Option<String>,
}

#[derive(Clone, Debug)]
struct Toucher {
    who: Who,
    edits: usize,
}

// Lines a session took out of the file that it no longer has (Gone): the
// session, unless kennel isn't sure which, and where they were.
#[derive(Clone, Debug)]
struct Removed {
    who: Option<Who>,
    gone: Gone,
}

// What one lookup found.
pub struct Found {
    lines: Vec<String>,
    groups: Vec<Group>,
    touchers: Vec<Toucher>,
    sessions: usize,
    took: Duration,
    // Why some sessions' lines show as unsure: "claude 3.0.1 transcripts
    // aren't fully read yet", once for each.
    unread: Vec<String>,
    // Newest first.
    removed: Vec<Removed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    // A group's heading and the prompt under it.
    Head(usize),
    Prompt(usize),
    // A line of the file (from 1), in a group.
    Code(usize, usize),
    Gap,
}

// The file being looked at.
pub struct Look {
    file: PathBuf,
    line: Option<usize>,
    progress: Arc<Progress>,
    found: Option<Result<Arc<Found>, String>>,
    rows: Vec<Row>,
    // The group the keys are on.
    picked: Option<usize>,
    scroll: UniformListScrollHandle,
    side: ScrollHandle,
    _task: Option<Task<()>>,
}

pub struct WhoView {
    pub query: Entity<InputState>,
    // The folder the finder lists, the open tab's project; None without a
    // tab, where a pasted or dropped path still works.
    pub(super) root: Option<PathBuf>,
    files: Option<Arc<Vec<Listed>>>,
    matches: Vec<usize>,
    // A path, or path:line, typed or pasted that names a file.
    pasted: Option<(PathBuf, Option<usize>)>,
    selected: usize,
    scroll: UniformListScrollHandle,
    pub look: Option<Look>,
    // Opened straight on a file, so esc closes instead of going back.
    direct: bool,
    // The project's changes, one commit per session (who_commits.rs),
    // shown over the finder.
    pub(super) commits: Option<Commits>,
    _listing: Option<Task<()>>,
    _changes: Subscription,
}

impl WhoView {
    fn new(root: Option<PathBuf>, window: &mut Window, cx: &mut Context<Workspace>) -> WhoView {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find a file, or paste path:line"));
        let changes = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter_who(cx);
                cx.notify();
            }
        });
        WhoView {
            query: input,
            root,
            files: None,
            matches: Vec::new(),
            pasted: None,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            look: None,
            direct: false,
            commits: None,
            _listing: None,
            _changes: changes,
        }
    }

    pub fn query(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    // Reading transcripts or listing files: a spinner turns.
    pub fn busy(&self) -> bool {
        if let Some(commits) = &self.commits {
            return commits.busy();
        }
        match &self.look {
            Some(look) => look.found.is_none(),
            None => self.files.is_none() && self.root.is_some(),
        }
    }

    // The finder's lines: a pasted path first, then the files.
    fn count(&self) -> usize {
        usize::from(self.pasted.is_some()) + self.matches.len()
    }

    pub fn step(&mut self, step: isize) {
        if self.commits.is_some() {
            return;
        }
        match &mut self.look {
            Some(look) => look.step(step),
            None => {
                let n = self.count();
                if n == 0 {
                    return;
                }
                let at = (self.selected as isize + step).clamp(0, n as isize - 1) as usize;
                self.selected = at;
                self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
            }
        }
    }

    // The file and line the finder's selection names.
    fn chosen(&self) -> Option<(PathBuf, Option<usize>)> {
        if let Some(pasted) = &self.pasted
            && self.selected == 0
        {
            return Some(pasted.clone());
        }
        let at = self.selected - usize::from(self.pasted.is_some());
        let file = &self.files.as_ref()?[*self.matches.get(at)?];
        Some((self.root.as_ref()?.join(&file.rel), None))
    }
}

impl Look {
    fn new(file: PathBuf, line: Option<usize>) -> Look {
        Look {
            file,
            line,
            progress: Arc::default(),
            found: None,
            rows: Vec::new(),
            picked: None,
            scroll: UniformListScrollHandle::new(),
            side: ScrollHandle::new(),
            _task: None,
        }
    }

    fn found(&self) -> Option<&Found> {
        self.found.as_ref()?.as_ref().ok().map(Arc::as_ref)
    }

    // Moves to the next group a session wrote, up or down.
    fn step(&mut self, step: isize) {
        let Some(found) = self.found() else {
            return;
        };
        let pickable: Vec<usize> = (0..found.groups.len())
            .filter(|&g| found.groups[g].who.is_some())
            .collect();
        let Some(&first) = pickable.first() else {
            return;
        };
        let at = match self
            .picked
            .and_then(|p| pickable.iter().position(|&g| g == p))
        {
            Some(i) => (i as isize + step.signum()).clamp(0, pickable.len() as isize - 1) as usize,
            None => 0,
        };
        let picked = pickable.get(at).copied().unwrap_or(first);
        self.picked = Some(picked);
        if let Some(row) = self.rows.iter().position(|r| *r == Row::Head(picked)) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    // The rows, the group the asked line is in picked, and that line in
    // view.
    fn settle(&mut self) {
        let Some(found) = self.found() else {
            return;
        };
        let rows = rows(found);
        let asked = self.line.and_then(|line| {
            let g = found
                .groups
                .iter()
                .position(|g| (g.start..=g.end).contains(&line))?;
            Some((line, g))
        });
        // A line no session kennel sees wrote picks nothing, so enter
        // doesn't open another session as if it were the line's; up and
        // down still pick one.
        let picked = match (self.line, asked) {
            (_, Some((_, g))) => Some(g).filter(|&g| found.groups[g].who.is_some()),
            (Some(_), None) => None,
            (None, None) => found.groups.iter().position(|g| g.who.is_some()),
        };
        self.picked = picked;
        if let Some((line, g)) = asked
            && let Some(row) = rows.iter().position(|r| *r == Row::Code(line, g))
        {
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        self.rows = rows;
    }

    // The line to ask about in a group: the one you asked about, if it is
    // in there, else its first.
    fn line_in(&self, g: &Group) -> usize {
        self.line
            .filter(|l| (g.start..=g.end).contains(l))
            .unwrap_or(g.start)
    }
}

// A look that goes (another file picked, back to the finder, closed) stops
// its read, which would otherwise keep up to eight threads busy beside the
// agents for nothing.
impl Drop for Look {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

// Each group's heading (and prompt, if there is one), its lines, and a gap
// before the next.
fn rows(found: &Found) -> Vec<Row> {
    let mut out = Vec::new();
    for (g, group) in found.groups.iter().enumerate() {
        if g > 0 {
            out.push(Row::Gap);
        }
        out.push(Row::Head(g));
        if group.who.as_ref().is_some_and(|w| w.prompt.is_some()) {
            out.push(Row::Prompt(g));
        }
        out.extend((group.start..=group.end).map(|n| Row::Code(n, g)));
    }
    out
}

// Every file in `root` that git would not ignore, newest first: hidden
// files and folders (.git, .claude) left out, at most FILES_MOST.
fn list_files(root: &Path) -> Vec<Listed> {
    let walk = ignore::WalkBuilder::new(root)
        .hidden(true)
        .require_git(false)
        .build();
    let mut out = Vec::new();
    for entry in walk.flatten() {
        if out.len() >= FILES_MOST {
            break;
        }
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let modified = entry.metadata().ok().and_then(|m| m.modified().ok());
        out.push(Listed {
            rel: rel.to_string_lossy().into_owned(),
            modified,
        });
    }
    out.sort_by_key(|f| Reverse(f.modified));
    out
}

// The files every word of the query matches, best first, at most SHOWN: a
// word found in a file's name counts more than in its folders, and a
// shorter path wins a tie. With no query, the newest files.
fn ranked(files: &[Listed], query: &str) -> Vec<usize> {
    let words: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect();
    if words.is_empty() {
        return (0..files.len().min(SHOWN)).collect();
    }
    let mut scored: Vec<(i32, usize, usize)> = files
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let name = Path::new(&f.rel)
                .file_name()
                .map_or(f.rel.as_str(), |n| n.to_str().unwrap_or(""));
            let mut total = 0;
            for word in &words {
                let in_name = fuzzy(word, name).map(|s| s + NAME_BONUS);
                total += in_name.into_iter().chain(fuzzy(word, &f.rel)).max()?;
            }
            Some((total, f.rel.len(), i))
        })
        .collect();
    scored.sort_by_key(|&(score, len, _)| (Reverse(score), len));
    scored.truncate(SHOWN);
    scored.into_iter().map(|(_, _, i)| i).collect()
}

// A query that names a file: a path, `~/path` or one inside `root`, with or
// without `:LINE` (or `:LINE:COLUMN`, as compilers print it) after it,
// quotes around it allowed.
fn pasted(query: &str, root: Option<&Path>, home: &Path) -> Option<(PathBuf, Option<usize>)> {
    let text = query.trim().trim_matches(|c| c == '"' || c == '\'');
    if text.is_empty() {
        return None;
    }
    let resolve = |file: &str| {
        let path = expand_home(file, home);
        if path.is_absolute() {
            Some(path)
        } else {
            root.map(|root| root.join(path))
        }
        .filter(|path| path.is_file())
    };
    let (file, lines) = why::split_place(text, |file| resolve(file).is_some()).ok()?;
    let path = resolve(file)?;
    Some((platform::canonical(&path), lines.map(|(first, _)| first)))
}

// Where each line of `file` came from, and the sessions that worked on it,
// with every account in `roots`. Slow the first time on a long history; run
// off the UI thread.
fn look_up(
    roots: &[Roots],
    file: &Path,
    cache: &Cache,
    progress: &Progress,
) -> Result<Found, String> {
    let started = Instant::now();
    let size = fs::metadata(file)
        .map_err(|err| format!("Couldn't read {}: {err}", file.display()))?
        .len();
    if size > FILE_BYTES {
        return Err("This file is too big to read line by line".into());
    }
    let index = Index::build_with(roots, file, cache, progress);
    // Left for another file or closed: what was read stays in the cache,
    // and this index, missing the rest, is never shown.
    if progress.stopped() {
        return Err("Stopped".into());
    }
    // Read once: an agent may change the file while the transcripts are
    // read, and the lines shown have to be the ones the answer is for.
    let text = fs::read(file).map_err(|err| format!("Couldn't read {}: {err}", file.display()))?;
    let text = String::from_utf8_lossy(&text);
    // Who wrote its lines and what was taken out of it come from one replay
    // of its edits.
    let (origins, gone) = index.both_in(file, &text);
    let lines: Vec<String> = text.lines().map(|l| l.replace('\t', "    ")).collect();
    let groups = index
        .spans(&origins, None)
        .into_iter()
        .map(|span| {
            let sure = span.confidence != Confidence::Unknown;
            let unread = span
                .edit
                .and_then(|i| index.unread_of(i))
                .map(|u| u.message());
            Group {
                start: span.start,
                end: span.end,
                who: span.edit.filter(|_| sure).map(|i| who(&index, i)),
                confidence: span.confidence,
                several: span.edit.is_some() && !sure && unread.is_none(),
                rough: span.rough,
                unread,
            }
        })
        .collect();
    let touchers = index
        .touchers(file)
        .into_iter()
        .filter_map(|s| {
            // Not counting what git brought in through its commands.
            let edits = index.edits_by(s, file);
            let last = *edits.last()?;
            Some(Toucher {
                who: who(&index, last),
                edits: edits.len(),
            })
        })
        .collect();
    let mut unread: Vec<String> = index
        .unread_near(file)
        .into_iter()
        .filter_map(|s| Some(s.unread.as_ref()?.message()))
        .collect();
    unread.sort();
    unread.dedup();
    let removed = gone
        .into_iter()
        .map(|gone| Removed {
            who: (gone.confidence != Confidence::Unknown).then(|| who(&index, gone.edit)),
            gone,
        })
        .collect();
    Ok(Found {
        lines,
        groups,
        touchers,
        sessions: index.sessions().len(),
        took: started.elapsed(),
        unread,
        removed,
    })
}

fn who(index: &Index, edit: usize) -> Who {
    let e = &index.edits()[edit];
    let s = &index.sessions()[e.session].session;
    Who {
        resume: Resume {
            provider: s.provider,
            id: s.id.clone(),
            // Often the first prompt, so masked like it.
            title: mask_secrets(&s.title),
            config: s.config.clone(),
            dir: s.cwd.clone(),
        },
        at: e.at,
        prompt: index.prompt(e).map(|p| fit(&mask_secrets(p), PROMPT)),
    }
}

// The question for the agent, with the file as it would name it: from its
// folder when the file is in there. Without a line (a session picked from
// the list beside the lines) it asks about the file.
fn question(file: &Path, line: Option<usize>, cwd: &Path) -> String {
    let name = match file.strip_prefix(cwd) {
        Ok(inside) if !inside.as_os_str().is_empty() => inside.display().to_string(),
        _ => file.display().to_string(),
    };
    match line {
        Some(line) => format!("Why did you write {name}:{line}?"),
        None => format!("Why did you change {name}?"),
    }
}

fn ago(ms: i64, now: SystemTime) -> String {
    let at = UNIX_EPOCH + Duration::from_millis(ms.max(0) as u64);
    match age(at, now).as_str() {
        "now" => "just now".into(),
        age => format!("{age} ago"),
    }
}

// What happened to lines taken out of a file of `lines` lines, and where,
// as `why --was` says it (why.rs, `gone_place`): lines with others put in
// their place were changed, not only taken out.
fn removed_place(gone: &Gone, lines: usize) -> (&'static str, String) {
    match gone.put.first() {
        None if gone.line > lines => ("removed", "at the end".to_string()),
        None => ("removed", format!("above line {}", gone.line)),
        Some(first) => ("changed", format!("at line {first}")),
    }
}

// What a group with no session to name says in its place. A diff that ran
// out of time on a long file doesn't know who wrote its lines, which is not
// saying a person did.
fn nobody(group: &Group) -> String {
    match &group.unread {
        Some(why) => format!("{why}, so Kennel won't guess"),
        None if group.several => {
            "Several sessions wrote the same text, so Kennel won't guess".into()
        }
        None if group.rough => "Kennel couldn't tell".into(),
        None => "Not from a session Kennel can see".into(),
    }
}

fn sure(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Exact => "Exact",
        Confidence::Likely => "Likely",
        Confidence::Unknown => "Unsure",
    }
}

impl Workspace {
    // The key: the finder for the open tab's project, or closed again.
    pub(super) fn who_wrote(
        &mut self,
        _: &crate::actions::WhoWrote,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(Overlay::Who(_)) = &self.overlay {
            return self.close_overlay(window, cx);
        }
        if !self.make_way(window, cx) {
            return;
        }
        let root = self.kennel.tab().map(|tab| project_of(&tab.spec.cwd));
        self.open_who(root, window, cx);
    }

    pub(super) fn open_who(
        &mut self,
        root: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let view = WhoView::new(root.clone(), window, cx);
        self.open_overlay(Overlay::Who(Box::new(view)), window, cx);
        let Some(root) = root else {
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let files = cx.background_spawn(async move { list_files(&root) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Who(view)) = &mut this.overlay {
                    view.files = Some(Arc::new(files));
                    this.refilter_who(cx);
                    cx.notify();
                }
            });
        });
        if let Some(Overlay::Who(view)) = &mut self.overlay {
            view._listing = Some(task);
        }
    }

    // Straight to a file: from a path in a tab, the library, or a drop.
    pub(super) fn show_who(
        &mut self,
        file: PathBuf,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // A path a tab printed may climb out with `..` or go through a link;
        // the transcripts and git name the folder it is really in.
        let file = platform::canonical(&file);
        if !matches!(self.overlay, Some(Overlay::Who(_))) {
            let root = file.parent().map(project_of);
            self.open_who(root, window, cx);
            if let Some(Overlay::Who(view)) = &mut self.overlay {
                view.direct = true;
            }
        }
        self.who_look(file, line, window, cx);
    }

    pub(super) fn refilter_who(&mut self, cx: &mut Context<Workspace>) {
        let home = self.kennel.home.clone();
        let Some(Overlay::Who(view)) = &mut self.overlay else {
            return;
        };
        let query = view.query(cx);
        view.pasted = pasted(&query, view.root.as_deref(), &home);
        view.matches = match &view.files {
            Some(files) => ranked(files, &query),
            None => Vec::new(),
        };
        view.selected = 0;
        view.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    // Reads where the file's lines came from, off the UI thread; the page
    // shows how far it has got meanwhile.
    fn who_look(
        &mut self,
        file: PathBuf,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let roots = self.kennel.accounts();
        let cache = self.who_cache.clone();
        let mut look = Look::new(file.clone(), line);
        let progress = look.progress.clone();
        let task = cx.spawn(async move |this, cx| {
            let asked = progress.clone();
            let found = cx
                .background_spawn(async move { look_up(&roots, &file, &cache, &progress) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Only into the look it was for, never one picked since, even
                // for the same file: a stopped read is missing transcripts.
                if let Some(Overlay::Who(view)) = &mut this.overlay
                    && let Some(look) = &mut view.look
                    && Arc::ptr_eq(&look.progress, &asked)
                    && look.found.is_none()
                {
                    look.found = Some(found.map(Arc::new));
                    look.settle();
                    cx.notify();
                }
            });
        });
        // The spinner's redraws (Workspace::sync_spin) move the count of
        // transcripts read while this runs.
        look._task = Some(task);
        if let Some(Overlay::Who(view)) = &mut self.overlay {
            view.look = Some(look);
        }
        window.focus(&self.overlay_focus, cx);
        cx.notify();
    }

    // Enter: the file picked in the finder, or the session of the group
    // picked in the lines.
    pub(super) fn submit_who(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Who(view)) = &self.overlay else {
            return;
        };
        if view.commits.is_some() {
            return self.make_commits(cx);
        }
        match &view.look {
            None => {
                if let Some((file, line)) = view.chosen() {
                    self.who_look(file, line, window, cx);
                }
            }
            Some(look) => {
                if let Some(g) = look.picked {
                    self.who_open_group(g, window, cx);
                }
            }
        }
    }

    // Esc goes back from a file to the finder it came from, then closes.
    pub(super) fn who_escape(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> bool {
        let Some(Overlay::Who(view)) = &mut self.overlay else {
            return false;
        };
        // Back from the commits to the finder; one being made goes on.
        if view.commits.take().is_some() {
            let focus = view.query.focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
            return true;
        }
        if view.look.is_none() || view.direct {
            return false;
        }
        view.look = None;
        let focus = view.query.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
        true
    }

    // A file dropped on the page.
    pub(super) fn who_dropped(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match paths.iter().find(|p| p.is_file()) {
            Some(file) => {
                let file = platform::canonical(file);
                self.who_look(file, None, window, cx);
            }
            None => self.toast("Drop a file, not a folder".into(), false, cx),
        }
    }

    fn who_open_group(&mut self, g: usize, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Who(view)) = &self.overlay else {
            return;
        };
        let Some(look) = &view.look else {
            return;
        };
        let Some(group) = look.found().and_then(|f| f.groups.get(g)) else {
            return;
        };
        let Some(who) = group.who.clone() else {
            return;
        };
        let line = look.line_in(group);
        let file = look.file.clone();
        self.who_open(who, &file, Some(line), window, cx);
    }

    // Opens the session: the tab that has it, or a new one woken into it.
    // Then a toast offers to type the question in, without sending it.
    fn who_open(
        &mut self,
        who: Who,
        file: &Path,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Err(err) = who.resume.check() {
            self.toast(format!("Can't open that session: {err}"), true, cx);
            return;
        }
        self.close_overlay(window, cx);
        let session = who.resume.session();
        let ask = question(file, line, &session.cwd);
        // Opened after a question (elsewhere.rs), it isn't offered the
        // question to type in.
        let id = session.id.clone();
        let then = move |this: &mut Workspace, window: &mut Window, cx: &mut Context<_>| {
            this.offer_ask(&id, ask, window, cx);
        };
        self.open_looked(session, Some(Box::new(then)), window, cx);
    }

    // The toast that offers to type the question into the tab that has the
    // session now.
    fn offer_ask(
        &mut self,
        session: &str,
        ask: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self
            .kennel
            .with_session(session)
            .and_then(|i| self.kennel.tabs.get(i))
            .map(|tab| (tab.id, tab.awake()))
        else {
            return;
        };
        // A tab that has it but sleeps wakes, so the agent can be asked.
        if !tab.1 {
            self.wake(tab.0, window, cx);
        }
        self.notice(
            Note::Done,
            "Opened its session".into(),
            Some(Act::Ask(session.to_string(), ask)),
            cx,
        );
    }

    // The toast's "Ask why": the question goes into the agent's prompt, and
    // enter stays yours to press. It goes to the tab that has the session
    // now, never to one that has moved on to another (a cleared
    // conversation is a new session that never wrote the line). A tab still
    // starting gets it once its program is up; one waiting on a question of
    // its own never gets it, since what kennel types could answer that
    // question.
    pub(super) fn ask_why(&mut self, session: &str, text: String, cx: &mut Context<Workspace>) {
        let Some(tab) = asked_tab(&self.kennel, session) else {
            let text = "That session isn't open in a tab any more";
            self.toast(text.into(), false, cx);
            return;
        };
        if tab.activity == kennel::term::Activity::Blocked {
            let text = "It's waiting on you. Answer it first, then ask.";
            self.toast(text.into(), false, cx);
            return;
        }
        match &tab.status {
            crate::app::Status::Running(run) if run.started => {
                let view = run.view.clone();
                view.update(cx, |view, cx| view.type_text(&text, cx));
            }
            crate::app::Status::Running(_) | crate::app::Status::Holding { .. } => {
                self.asks.insert(tab.id, (session.to_string(), text));
            }
            _ => self.toast(super::composer::wake_first(), false, cx),
        }
    }

    // A tab's program printed its first output: a question waiting for it
    // goes in a moment later.
    pub(super) fn ask_when_started(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some((session, text)) = self.asks.remove(&id) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ASK_AFTER).await;
            let _ = this.update(cx, |this, cx| this.ask_why(&session, text, cx));
        })
        .detach();
    }

    pub(super) fn render_who(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let viewport = window.viewport_size();
        let width = modal_width(WIDTH, window);
        let height = sheet_height(viewport);
        let committing = matches!(&self.overlay, Some(Overlay::Who(v)) if v.commits.is_some());
        let looking =
            committing || matches!(&self.overlay, Some(Overlay::Who(v)) if v.look.is_some());
        // The finder is as tall as its list; a file's lines take the page.
        // The page itself always fills the sheet, so a file held over it
        // anywhere is taken, and the ring runs round the sheet's whole edge.
        let body = if committing {
            self.render_commits(&t, cx)
        } else if looking {
            self.who_lines(width, &t, cx)
        } else {
            self.who_finder(&t, cx)
        };
        // A file held over the page: the accent's soft wash and a ring of it
        // just inside the sheet's edge, drawn as a shadow so nothing moves.
        // overflow_hidden clips to a rectangle only, so the page takes the
        // sheet's own corners or the wash and ring would show past them.
        let (tint, ring) = (t.accent_soft, drop_ring(&t));
        div()
            .id("who")
            .flex()
            .flex_col()
            .w(width)
            .h(height)
            .rounded(px(R_LG))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(tint).shadow(ring.clone()))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.who_dropped(paths.paths(), window, cx)
            }))
            .child(body)
            .into_any_element()
    }

    // The finder: the query, the files that match it, and the keys.
    fn who_finder(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let Some(Overlay::Who(view)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let home = &self.kennel.home;
        let spinner = view
            .busy()
            .then(|| marks::spinner(t.text_muted).into_any_element());
        let folder = view.root.as_ref().map(|root| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S4))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(icon(IconName::Folder.path(), ICON_SM, t.text_muted))
                .child(middle(&tilde(root, home), 36))
                .into_any_element()
        });
        let header = search_row(&view.query, "File", spinner.into_iter().chain(folder), t);
        let query = view.query(cx);
        let count = view.count();
        let list = if count > 0 {
            let words: Vec<String> = query
                .to_lowercase()
                .split_whitespace()
                .map(String::from)
                .collect();
            let list = uniform_list(
                "who-files",
                count,
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    this.who_file_rows(range, &words, cx)
                }),
            )
            .track_scroll(&view.scroll)
            .size_full();
            let shown = count.clamp(LISTED_FEW, LISTED_MOST) as f32;
            div()
                .id("who-list")
                .list_box("Files")
                .relative()
                .flex_none()
                .h(px(shown * FILE_ROW + 2. * LIST_PAD))
                .p(px(LIST_PAD))
                .child(super::scroll::elastic(
                    "who-wrote-band-2",
                    &view.scroll,
                    list,
                ))
                .vertical_scrollbar(&view.scroll)
                .into_any_element()
        } else {
            let (title, line) = match (&view.root, &view.files) {
                (None, _) => (
                    "No project open".to_string(),
                    "Paste a path:line, or drop a file here".to_string(),
                ),
                (Some(_), None) => ("Listing the project's files…".into(), String::new()),
                (Some(_), Some(_)) if query.trim().is_empty() => (
                    "No files here".into(),
                    "Paste a path:line, or drop a file here".into(),
                ),
                (Some(_), Some(_)) => (
                    format!("No file matches {}", quoted(&query)),
                    "Paste a path:line, or drop a file here".into(),
                ),
            };
            div()
                .flex()
                .flex_none()
                .h(px(LISTED_FEW as f32 * FILE_ROW + 2. * LIST_PAD))
                .items_center()
                .justify_center()
                .child(empty_state(IconName::Search.path(), title, line, t))
                .into_any_element()
        };
        let files = view.files.as_ref().map_or(0, |f| f.len());
        let counted = match files {
            0 => String::new(),
            1 => "1 file".into(),
            n if n >= FILES_MOST => format!("The first {n} files"),
            n => format!("{n} files"),
        };
        let commit = view.root.is_some().then(|| {
            button_sized("who-commits", "Commit by Session", Kind::Ghost, Size::Sm, t)
                .tooltip(tooltip(
                    "Split the changes not committed yet into one commit per session",
                    None,
                ))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(|this, _, window, cx| this.plan_commits(window, cx)))
                .into_any_element()
        });
        let footer = palette_footer(counted, commit, t);
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(divider(false, t))
            .child(list)
            .child(footer)
            .into_any_element()
    }

    fn who_file_rows(
        &mut self,
        range: Range<usize>,
        words: &[String],
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let home = self.kennel.home.clone();
        let Some(Overlay::Who(view)) = self.listed_overlay() else {
            return Vec::new();
        };
        let pasted = usize::from(view.pasted.is_some());
        range
            .filter_map(|ix| {
                let selected = ix == view.selected;
                let (name, folder, marks_in) = if ix < pasted {
                    let (file, line) = view.pasted.as_ref()?;
                    let name = match line {
                        Some(line) => format!("{}:{line}", tilde(file, &home)),
                        None => tilde(file, &home),
                    };
                    (name, Some("As typed".to_string()), Vec::new())
                } else {
                    let f = &view.files.as_ref()?[*view.matches.get(ix - pasted)?];
                    let path = Path::new(&f.rel);
                    let name = path.file_name()?.to_string_lossy().into_owned();
                    let folder = path
                        .parent()
                        .map(|p| p.display().to_string())
                        .filter(|p| !p.is_empty());
                    let marks_in = words
                        .iter()
                        .filter_map(|w| fuzzy_marks(w, &name))
                        .flatten()
                        .collect();
                    (name, folder, marks_in)
                };
                Some(
                    super::controls::row(("who-file", ix), selected, FILE_ROW, &t)
                        .w_full()
                        .px(px(INSET_X))
                        .gap(px(MARK_GAP))
                        .child(icon("icons/file.svg", MARK, t.text_muted))
                        .child(
                            div()
                                .flex_none()
                                .max_w(relative(0.6))
                                .truncate()
                                .typ(Type::Body)
                                .text_color(t.text_primary)
                                .child(emphasized(name, marks_in, None)),
                        )
                        .children(folder.map(|folder| {
                            div()
                                .min_w_0()
                                .truncate()
                                .typ(Type::Mono)
                                .text_color(t.text_muted)
                                .child(folder)
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(Overlay::Who(view)) = &mut this.overlay {
                                view.selected = ix;
                            }
                            this.submit_who(window, cx);
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }

    // The file's lines in groups, and the sessions that worked on it.
    fn who_lines(&self, width: Pixels, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let Some(Overlay::Who(view)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let Some(look) = &view.look else {
            return Empty.into_any_element();
        };
        let home = &self.kennel.home;
        let back = (!view.direct).then(|| {
            icon_button(
                "who-back",
                IconName::ArrowLeft.path(),
                "Back to the Files",
                t,
            )
            .tooltip(tooltip_keyed("Back to the Files", keys::fixed("escape")))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                this.who_escape(window, cx);
            }))
            .into_any_element()
        });
        let said = match &look.found {
            Some(Ok(found)) => Some(match found.touchers.len() {
                0 => "No session Kennel can see edited it".to_string(),
                1 => "1 session worked on it".into(),
                n => format!("{n} sessions worked on it"),
            }),
            None | Some(Err(_)) => None,
        };
        // The path is shortened from its start, as everywhere else, so the
        // file's name and the line stay in view in a narrow window.
        let room = width
            - px(if back.is_some() {
                S8 + H_ICON_BUTTON + S8
            } else {
                S16
            })
            - px(S16)
            - said
                .as_ref()
                .map_or(px(0.), |s| px(text_width(s, 6.5) + S8));
        let path = tilde(&look.file, home);
        let chars = (room / px(MONO_AVG)).floor().max(0.) as usize;
        let place = place_shown(&path, look.line, chars);
        let full = place_shown(&path, look.line, usize::MAX);
        let shortened = place != full;
        let status = div().flex_none().children(said);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(H_SEARCH))
            .pl(px(if back.is_some() { S8 } else { S16 }))
            .pr(px(S16))
            .children(back)
            .child(
                div()
                    .id("who-place")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Mono)
                    .text_color(t.text_primary)
                    .child(place)
                    .when(shortened, |el| {
                        el.tooltip(tooltip(full, None))
                            .tooltip_show_delay(tooltip_delay())
                    }),
            )
            .child(status.typ(Type::Small).text_color(t.text_muted));
        let body = match &look.found {
            None => reading(&look.progress, t),
            Some(Err(err)) => div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(empty_state(
                    IconName::FileText.path(),
                    err.clone(),
                    String::new(),
                    t,
                ))
                .into_any_element(),
            Some(Ok(found)) => {
                let side = self.who_side(found, look, t, cx);
                let rows = look.rows.len();
                let list_width = width - px(SIDE) - px(1.);
                let list = uniform_list(
                    "who-lines",
                    rows,
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        this.who_rows(range, list_width, cx)
                    }),
                )
                .track_scroll(&look.scroll)
                .size_full();
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .relative()
                            .w(list_width)
                            .h_full()
                            .py(px(S8))
                            .child(super::scroll::elastic(
                                "who-wrote-band-3",
                                &look.scroll,
                                list,
                            ))
                            .vertical_scrollbar(&look.scroll),
                    )
                    .child(divider(true, t))
                    .child(side)
                    .into_any_element()
            }
        };
        let took = look
            .found()
            .map(|f| {
                let sessions = match f.sessions {
                    1 => "1 session".to_string(),
                    n => format!("{n} sessions"),
                };
                format!("{sessions} read in {:.1} seconds", f.took.as_secs_f32())
            })
            .unwrap_or_default();
        let footer = palette_footer(took, None, t);
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(divider(false, t))
            .child(body)
            .child(footer)
            .into_any_element()
    }

    fn who_rows(
        &mut self,
        range: Range<usize>,
        list_width: Pixels,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Who(view)) = self.listed_overlay() else {
            return Vec::new();
        };
        let Some(look) = &view.look else {
            return Vec::new();
        };
        let Some(found) = look.found() else {
            return Vec::new();
        };
        let now = SystemTime::now();
        let code_chars = (f32::from(list_width - px(GUTTER + 3. * S12)) / f32::from(px(MONO_AVG)))
            .floor()
            .max(8.) as usize;
        range
            .filter_map(|ix| {
                let row = *look.rows.get(ix)?;
                let g = match row {
                    Row::Head(g) | Row::Prompt(g) | Row::Code(_, g) => g,
                    Row::Gap => return Some(div().h(px(ROW)).into_any_element()),
                };
                let group = &found.groups[g];
                let picked = look.picked == Some(g);
                // The run of lines a session wrote has a thin line down its
                // left, in the accent for the group that is picked.
                let edge = if picked { t.accent } else { t.border_subtle };
                let base = div()
                    .id(("who-row", ix))
                    .relative()
                    .flex()
                    .items_center()
                    .w_full()
                    .overflow_hidden()
                    .h(px(ROW))
                    .pl(px(S12))
                    .pr(px(S12))
                    .child(
                        div()
                            .absolute()
                            .left(px(S4))
                            .top_0()
                            .bottom_0()
                            .w(px(EDGE))
                            .rounded(px(R_BAR))
                            .bg(edge),
                    );
                let el = match row {
                    Row::Head(_) => match &group.who {
                        Some(who) => {
                            let lines = if group.start == group.end {
                                format!("line {}", group.start)
                            } else {
                                format!("lines {}–{}", group.start, group.end)
                            };
                            let hover = if picked { t.selected_hover } else { t.hover };
                            base.gap(px(S6))
                                .rounded(px(R_SM))
                                .when(picked, |el| lift(el, &t))
                                .hover(move |s| s.bg(hover))
                                .child(marks::provider_at(
                                    who.resume.provider,
                                    ICON_SM,
                                    t.text_secondary,
                                    &t,
                                ))
                                .child(
                                    div()
                                        .typ(Type::BodyStrong)
                                        .text_color(t.text_primary)
                                        .child(who.resume.provider.name()),
                                )
                                .child(
                                    div()
                                        .typ(Type::Caption)
                                        .text_color(t.text_muted)
                                        .child(ago(who.at, now)),
                                )
                                .child(badge(
                                    sure(group.confidence),
                                    if group.confidence == Confidence::Exact {
                                        Tone::Ok
                                    } else {
                                        Tone::Neutral
                                    },
                                    &t,
                                ))
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .flex_none()
                                        .typ(Type::Caption)
                                        .text_color(t.text_muted)
                                        .child(lines),
                                )
                                // enter opens the picked group, so only
                                // its tooltip names it.
                                .when(picked, |el| {
                                    el.tooltip(tooltip_keyed(
                                        "Open this session",
                                        keys::fixed("enter"),
                                    ))
                                })
                                .when(!picked, |el| el.tooltip(tooltip("Open this session", None)))
                                .tooltip_show_delay(tooltip_delay())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.who_open_group(g, window, cx)
                                }))
                        }
                        None => base.child(
                            div()
                                .typ(Type::Small)
                                .text_color(t.text_muted)
                                .child(nobody(group)),
                        ),
                    },
                    Row::Prompt(_) => {
                        let prompt = group
                            .who
                            .as_ref()
                            .and_then(|w| w.prompt.clone())
                            .unwrap_or_default();
                        base.pl(px(S12 + ICON_SM + S6)).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .typ(Type::Small)
                                .text_color(t.text_secondary)
                                .child(format!("“{prompt}”")),
                        )
                    }
                    Row::Code(n, _) => {
                        let asked = look.line == Some(n);
                        let text = found.lines.get(n - 1).map_or("", String::as_str);
                        let code = if text.chars().count() > code_chars {
                            fit(text, code_chars)
                        } else {
                            text.to_string()
                        };
                        let color = if asked {
                            t.text_primary
                        } else if group.who.is_some() {
                            t.text_secondary
                        } else {
                            t.text_muted
                        };
                        // A line a session wrote picks its group, the line
                        // asked about too; that one keeps its tint under
                        // the pointer.
                        let hover = t.hover;
                        let pickable = group.who.is_some();
                        base.when(asked, |el| el.bg(t.accent_soft))
                            .when(pickable && !asked, |el| el.hover(move |s| s.bg(hover)))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(GUTTER))
                                    .pr(px(S12))
                                    .text_right()
                                    .typ(Type::Mono)
                                    .text_color(t.text_muted)
                                    .child(n.to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .typ(Type::Mono)
                                    .text_color(color)
                                    .child(code),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Overlay::Who(view)) = &mut this.overlay
                                    && let Some(look) = &mut view.look
                                    && look.found().is_some_and(|f| f.groups[g].who.is_some())
                                {
                                    look.picked = Some(g);
                                    cx.notify();
                                }
                            }))
                    }
                    Row::Gap => base,
                };
                Some(el.into_any_element())
            })
            .collect()
    }

    // "Sessions on This File", the latest first: a click opens
    // one at the last line it wrote.
    fn who_side(
        &self,
        found: &Found,
        look: &Look,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let now = SystemTime::now();
        let rows: Vec<AnyElement> = found
            .touchers
            .iter()
            .enumerate()
            .map(|(i, toucher)| {
                let who = toucher.who.clone();
                let file = look.file.clone();
                // The line asked about may be another session's.
                let line = None;
                let edits = match toucher.edits {
                    1 => "1 edit".to_string(),
                    n => format!("{n} edits"),
                };
                let hover = t.hover;
                let label = format!("Open {}", who.resume.title);
                ringed(div().id(("who-session", i)), Role::Button, label, t)
                    .flex()
                    .flex_col()
                    .gap(px(S2))
                    .px(px(S8))
                    .py(px(S6))
                    .rounded(px(R_SM))
                    .hover(move |s| s.bg(hover))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S6))
                            .child(marks::provider_at(
                                who.resume.provider,
                                ICON_SM,
                                t.text_secondary,
                                t,
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .typ(Type::Body)
                                    .text_color(t.text_primary)
                                    .child(who.resume.title.clone()),
                            ),
                    )
                    .child(
                        div()
                            .pl(px(ICON_SM + S6))
                            .typ(Type::Caption)
                            .text_color(t.text_muted)
                            .child(format!("{edits} · {}", ago(who.at, now))),
                    )
                    .tooltip(tooltip("Open this session", None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.who_open(who.clone(), &file, line, window, cx)
                    }))
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .px(px(S8))
                .typ(Type::Prose)
                .text_color(t.text_muted)
                .child("None that Kennel can see")
        });
        // A wrong answer is worse than none: a session kennel can't fully
        // read shows as unsure, and this says why.
        let unread = found.unread.iter().map(|why| {
            div()
                .px(px(S8))
                .pb(px(S8))
                .typ(Type::Small)
                .text_color(t.warn_text)
                .child(format!(
                    "{why}, so the lines its sessions wrote show as unsure"
                ))
        });
        div()
            .relative()
            .flex_none()
            .w(px(SIDE))
            .h_full()
            .bg(t.bg_chrome)
            .child(super::scroll::elastic(
                "who-side-band",
                &look.side,
                div()
                    .id("who-side")
                    .size_full()
                    .flex()
                    .flex_col()
                    .p(px(S8))
                    .overflow_y_scroll()
                    .track_scroll(&look.side)
                    .children(unread)
                    .child(section_label("Sessions on This File", t).pl(px(S8)))
                    .children(rows)
                    .children(empty)
                    .children(self.who_removed(found, look, t, cx)),
            ))
            .vertical_scrollbar(&look.side)
            .into_any_element()
    }

    // "Removed or Changed Here": what sessions took out at the line asked about (or
    // anywhere in the file, without one) that the file no longer has,
    // newest first. None when there is nothing.
    fn who_removed(
        &self,
        found: &Found,
        look: &Look,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        let shown: Vec<&Removed> = (found.removed.iter())
            .filter(|r| look.line.is_none_or(|n| r.gone.near(n, n)))
            .take(REMOVED_SHOWN)
            .collect();
        if shown.is_empty() {
            return None;
        }
        let now = SystemTime::now();
        let label = match look.line {
            Some(_) => "Removed or Changed Here",
            None => "Removed or Changed in This File",
        };
        let rows = shown.into_iter().enumerate().map(|(i, removed)| {
            let gone = &removed.gone;
            let count = match gone.lines.len() {
                1 => "1 line".to_string(),
                n => format!("{n} lines"),
            };
            let first = gone.lines.iter().find(|l| !l.trim().is_empty());
            let first = first.map(|l| fit(&mask_secrets(l.trim()), REMOVED_CHARS));
            let (verb, place) = removed_place(gone, found.lines.len());
            let row = div()
                .id(("who-removed", i))
                .flex()
                .flex_col()
                .gap(px(S2))
                .px(px(S8))
                .py(px(S6))
                .rounded(px(R_SM));
            let Some(who) = removed.who.clone() else {
                return row
                    .child(
                        div()
                            .typ(Type::Body)
                            .text_color(t.text_primary)
                            .child(format!("{count} {verb} {place}")),
                    )
                    .child(
                        div()
                            .typ(Type::Caption)
                            .text_color(t.text_muted)
                            .child(format!("Kennel isn't sure which session {verb} them")),
                    )
                    .children(
                        first.map(|l| div().typ(Type::Mono).text_color(t.text_muted).child(l)),
                    )
                    .into_any_element();
            };
            let file = look.file.clone();
            let hover = t.hover;
            let agent = who.resume.provider.name();
            let prompt = who.prompt.clone();
            let when = ago(who.at, now);
            let name = format!("Open {}", who.resume.title);
            ringed(row, Role::Button, name, t)
                .hover(move |s| s.bg(hover))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S6))
                        .child(marks::provider_at(
                            who.resume.provider,
                            ICON_SM,
                            t.text_secondary,
                            t,
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .typ(Type::Body)
                                .text_color(t.text_primary)
                                .child(format!("{agent} {verb} {count} {place}")),
                        ),
                )
                .child(
                    div()
                        .pl(px(ICON_SM + S6))
                        .typ(Type::Caption)
                        .text_color(t.text_muted)
                        .child(match &prompt {
                            Some(p) => format!("{when} · {} · “{p}”", sure(gone.confidence)),
                            None => format!("{when} · {}", sure(gone.confidence)),
                        }),
                )
                .children(first.map(|l| {
                    div()
                        .pl(px(ICON_SM + S6))
                        .truncate()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .child(format!("- {l}"))
                }))
                .tooltip(tooltip("Open this session", None))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.who_open(who.clone(), &file, None, window, cx)
                }))
                .into_any_element()
        });
        Some(
            div()
                .flex()
                .flex_col()
                .pt(px(S12))
                .child(section_label(label, t).pl(px(S8)))
                .children(rows)
                .into_any_element(),
        )
    }
}

// The page while the transcripts are read: how many of how many, on a bar,
// laid out like an empty state so the page doesn't jump when it fills.
// Commit by session shows the same while it works out its plan.
pub(super) fn reading(far: &Progress, t: &Tokens) -> AnyElement {
    let (read, total) = far.get();
    let (text, fraction) = match total {
        0 => ("Finding the sessions that worked here…".to_string(), 0.),
        total => (
            format!("Reading {read} of {total} transcripts…"),
            read as f32 / total as f32,
        ),
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(S8))
        .px(px(S16))
        .child(marks::spinner(t.text_muted).size(px(ICON_LG)))
        .child(
            div()
                .mt(px(S4))
                .typ(Type::Heading)
                .text_color(t.text_primary)
                .child(text),
        )
        .child(
            div()
                .w_full()
                .max_w(px(W_EMPTY_LINE))
                .child(progress(fraction, Tone::Accent, t)),
        )
        .child(
            div()
                .max_w(px(W_EMPTY_LINE))
                .text_center()
                .typ(Type::Prose)
                .text_color(t.text_muted)
                .child(
                    "The first time in a project takes longest; after that only what's new is read",
                ),
        )
        .into_any_element()
}

// The ring a file held over the page draws just inside its edge: 2 px of
// the accent, drawn inside, round where the page is (render_who).
fn drop_ring(t: &Tokens) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: t.accent,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(S2),
        inset: true,
    }]
}

// The tab whose session is `session` now.
fn asked_tab<'a>(kennel: &'a Kennel, session: &str) -> Option<&'a Tab> {
    kennel.tabs.get(kennel.with_session(session)?)
}

// The checkout a folder is in, or the folder itself.
fn project_of(dir: &Path) -> PathBuf {
    Checkout::find(dir).map_or_else(|| dir.to_path_buf(), |c| c.top)
}

// A file's path and line in `chars` characters at most: the path loses its
// start first, and the line number is never cut.
fn place_shown(path: &str, line: Option<usize>, chars: usize) -> String {
    let suffix = line.map(|l| format!(":{l}")).unwrap_or_default();
    let room = chars.saturating_sub(suffix.chars().count()).max(PLACE_MIN);
    start(path, room) + &suffix
}

// Fewer characters than this of a path say nothing, so the header keeps
// them even when the row has to cut them off.
const PLACE_MIN: usize = 8;

#[cfg(test)]
mod tests {
    // Not super::*: gpui_kit's glob brings in a `test` macro that shadows
    // the built-in one.
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use kennel::edits::{Confidence, Gone};
    use kennel::platform;

    use super::{
        Found, Group, Listed, Look, Row, Who, asked_tab, list_files, nobody, pasted, place_shown,
        question, ranked, removed_place, rows,
    };
    use crate::app::Kennel;
    use crate::doorbell::Resume;
    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    #[test]
    fn a_narrow_header_keeps_the_file_name_and_the_line() {
        let path = "~/Coding/kennel/desktop/src/ui/who_wrote.rs";
        assert_eq!(place_shown(path, Some(123), 100), format!("{path}:123"));
        assert_eq!(place_shown(path, None, 100), path);
        let shown = place_shown(path, Some(123), 20);
        assert_eq!(shown, "…ui/who_wrote.rs:123");
        assert_eq!(shown.chars().count(), 20);
        // However narrow, the line and the end of the name stay.
        assert!(place_shown(path, Some(123), 0).ends_with("ote.rs:123"));
    }

    #[test]
    fn lines_taken_out_at_the_end_say_so() {
        let gone = |line, put: &[usize]| Gone {
            edit: 0,
            lines: vec!["x".into()],
            put: put.to_vec(),
            line,
            confidence: Confidence::Exact,
        };
        let place = |g: Gone| {
            let (verb, place) = removed_place(&g, 10);
            format!("{verb} {place}")
        };
        assert_eq!(place(gone(11, &[])), "removed at the end");
        assert_eq!(place(gone(4, &[])), "removed above line 4");
        assert_eq!(place(gone(4, &[4, 5])), "changed at line 4");
    }

    #[test]
    fn lines_a_diff_out_of_time_couldnt_place_are_not_called_a_persons() {
        let group = |rough| Group {
            start: 1,
            end: 1,
            who: None,
            confidence: Confidence::Unknown,
            several: false,
            rough,
            unread: None,
        };
        assert_eq!(nobody(&group(true)), "Kennel couldn't tell");
        assert_eq!(nobody(&group(false)), "Not from a session Kennel can see");
    }

    #[test]
    fn the_question_goes_only_to_the_tab_that_has_the_session_now() {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let spec = |session: &str| TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: "/home/me/api".into(),
            provider: Provider::Claude,
            session: Some(session.into()),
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
        k.insert(spec("aaaa"), None);
        k.insert(spec("bbbb"), None);
        let b = k.tabs[1].id;
        assert_eq!(asked_tab(&k, "bbbb").map(|t| t.id), Some(b));
        // The conversation was cleared: the tab runs a new session, which
        // never wrote the line.
        k.tabs[1].spec.session = Some("cccc".into());
        assert!(asked_tab(&k, "bbbb").is_none());
    }

    fn listed(rel: &str, age: u64) -> Listed {
        Listed {
            rel: rel.into(),
            modified: Some(SystemTime::now() - Duration::from_secs(age)),
        }
    }

    #[test]
    fn files_rank_by_their_names_first() {
        let files = [
            listed("docs/app-notes.md", 30),
            listed("src/app.rs", 20),
            listed("src/ui/application/mod.rs", 10),
        ];
        let rels = |q: &str| -> Vec<&str> {
            ranked(&files, q)
                .into_iter()
                .map(|i| files[i].rel.as_str())
                .collect()
        };
        assert_eq!(rels("app")[0], "src/app.rs");
        assert_eq!(rels("ui app"), ["src/ui/application/mod.rs"]);
        assert!(rels("zzz").is_empty());
        // No query: as listed, which is newest first.
        assert_eq!(rels("").len(), 3);
    }

    #[test]
    fn a_pasted_path_with_a_line_names_the_file() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("api");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/app.rs"), "fn main() {}\n").unwrap();
        let file = platform::canonical(&root.join("src/app.rs"));
        let at = |q: &str| pasted(q, Some(&root), home.path());
        assert_eq!(at("src/app.rs:12"), Some((file.clone(), Some(12))));
        assert_eq!(at("  'src/app.rs'  "), Some((file.clone(), None)));
        assert_eq!(at("~/api/src/app.rs:3-9"), Some((file.clone(), Some(3))));
        // As compilers print it, with the column after the line.
        assert_eq!(at("src/app.rs:12:5"), Some((file.clone(), Some(12))));
        assert_eq!(at("src/app.rs:12:5:"), None);
        assert_eq!(at(&format!("{}:1", file.display())), Some((file, Some(1))));
        assert_eq!(at("src/gone.rs:1"), None);
        assert_eq!(at("src"), None);
        assert_eq!(pasted("src/app.rs", None, home.path()), None);
    }

    #[test]
    fn listing_leaves_out_what_git_ignores() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("target/debug")).unwrap();
        fs::create_dir_all(root.join(".claude/worktrees/x")).unwrap();
        fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
        fs::write(root.join("src/a.rs"), "a").unwrap();
        fs::write(root.join("notes.log"), "x").unwrap();
        fs::write(root.join("target/debug/big"), "x").unwrap();
        fs::write(root.join(".claude/worktrees/x/a.rs"), "x").unwrap();
        let mut rels: Vec<String> = list_files(root).into_iter().map(|f| f.rel).collect();
        rels.sort();
        assert_eq!(rels, [crate::shown("src/a.rs")]);
    }

    #[test]
    fn groups_make_a_heading_a_prompt_and_their_lines() {
        let who = Who {
            resume: Resume {
                provider: kennel::provider::Provider::Claude,
                id: "a".into(),
                title: "t".into(),
                config: PathBuf::new(),
                dir: PathBuf::from("/work/api"),
            },
            at: 0,
            prompt: Some("add serve".into()),
        };
        let found = Found {
            lines: vec!["a".into(), "b".into(), "c".into()],
            groups: vec![
                Group {
                    start: 1,
                    end: 1,
                    who: None,
                    confidence: Confidence::Unknown,
                    several: false,
                    rough: false,
                    unread: None,
                },
                Group {
                    start: 2,
                    end: 3,
                    who: Some(who),
                    confidence: Confidence::Exact,
                    several: false,
                    rough: false,
                    unread: None,
                },
            ],
            touchers: Vec::new(),
            sessions: 1,
            took: Duration::ZERO,
            unread: Vec::new(),
            removed: Vec::new(),
        };
        assert_eq!(
            rows(&found),
            [
                Row::Head(0),
                Row::Code(1, 0),
                Row::Gap,
                Row::Head(1),
                Row::Prompt(1),
                Row::Code(2, 1),
                Row::Code(3, 1),
            ]
        );
        let found = Arc::new(found);
        // Asked about a line no session kennel sees wrote: enter must not
        // open another session as if it had written it.
        let mut look = Look::new(PathBuf::from("/work/api/a.rs"), Some(1));
        look.found = Some(Ok(found.clone()));
        look.settle();
        assert_eq!(look.picked, None);
        look.step(1);
        assert_eq!(look.picked, Some(1));
        // Asked about nothing in particular: the first run a session wrote.
        let mut look = Look::new(PathBuf::from("/work/api/a.rs"), None);
        look.found = Some(Ok(found.clone()));
        look.settle();
        assert_eq!(look.picked, Some(1));
        let mut look = Look::new(PathBuf::from("/work/api/a.rs"), Some(3));
        look.found = Some(Ok(found));
        look.settle();
        assert_eq!(look.picked, Some(1));
        let group = &look.found().unwrap().groups[1];
        assert_eq!(look.line_in(group), 3);
        let api = Path::new("/work/api");
        assert_eq!(
            question(Path::new("/work/api/src/a.rs"), Some(3), api),
            "Why did you write src/a.rs:3?"
        );
        assert_eq!(
            question(Path::new("/elsewhere/a.rs"), Some(1), api),
            "Why did you write /elsewhere/a.rs:1?"
        );
        assert_eq!(
            question(Path::new("/work/api/a.rs"), None, api),
            "Why did you change a.rs?"
        );
    }
}
