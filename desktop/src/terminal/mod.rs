mod a11y;
mod blink;
mod blocks;
mod child_size;
mod element;
mod find;
mod hints;
mod ime;
mod input;
mod layout;
mod metrics;
mod mouse;
mod palette;
mod resume;
mod running;
mod still;

pub use still::{still, still_size};
mod spots;

pub use find::{FIND_CONTEXT, OpenFind, ToggleFindCase, ToggleFindRegex};
pub use hints::{Picked, ShowHints};
pub use input::{PlainClick, link_click, link_held, plain_click};
#[cfg(test)]
pub use metrics::offer_for_test;
pub use metrics::{Look, Room, family, monospace_families, own_family, pick_family, set_family};
pub use spots::{CLICK_WAIT, LinkContext, Target, on_own_thread};

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use alacritty_terminal::term::search::RegexSearch;
use async_channel::Receiver;
use gpui_kit::component::input as field;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::keys;
use kennel::launch::Launch;
use kennel::program_status::Said;
use kennel::resume::Record;
use kennel::signs::{Listen, Reader, Source, Told};
use kennel::term::{Activity, Colors, Ended, Found, Link, ProgramCopy, Screen};
use kennel::watch::{self, Watch, Watching};

use crate::open_file::Place;
use crate::platform::{self, System};
use crate::prefs::OptionAsMeta;
use crate::pty::{Pty, PtyEvent};
use crate::ui::motion;
use crate::ui::scroll::Band;
use crate::ui::style::px;
use crate::ui::theme;
use blink::Blink;
use child_size::ChildSize;
use element::TermElement;
use metrics::{Geometry, Metrics, PAD_X, PAD_Y, TermFont};
use palette::Palette;

// One pump turn takes at most this much output. When more is already queued
// after a turn, the pump pauses before the next one: under a flood (yes, cat
// of a big file) the queue refills as fast as it drains, and GPUI runs ready
// main-thread tasks back to back, so without the pause no key or frame would
// get through.
const BATCH_BYTES: usize = 512 * 1024;
const FLOOD_PAUSE: Duration = Duration::from_millis(4);
// How often a terminal draws new output while kennel is not the app in
// front: four frames a second keeps it live without the battery cost.
const BACKGROUND_FRAME: Duration = Duration::from_millis(250);
// Between a message kennel pastes in and the enter that sends it.
const SEND_AFTER: Duration = Duration::from_millis(150);
// A waking tab's last screen stays over its terminal at most this long,
// whether the program has printed or not (see hold_left).
const HOLD_AT_MOST: Duration = Duration::from_millis(2500);
// A live screen that has drawn about as much as the old one is whole once
// it has been quiet this long. Claude in kennel sends no synchronized
// updates, and its start has gaps of 400 ms between bursts.
const HOLD_QUIET: Duration = Duration::from_millis(700);
// The end of a synchronized update (mode 2026).
const SYNC_END: &[u8] = b"\x1b[?2026l";

pub const KEY_CONTEXT: &str = "Terminal";

gpui_kit::actions!(
    terminal,
    [
        CopySelection,
        Paste,
        SelectAll,
        ClearScreen,
        ResetTerminal,
        LineStart,
        LineEnd,
        WordBack,
        WordForward,
        DeleteToLineStart
    ]
);

// The keys for copy, paste, find and the rest are in keys.rs with kennel's
// others.
pub fn bind(cx: &mut App) {
    cx.bind_keys([
        // gpui-component binds it everywhere to open its inspector.
        KeyBinding::new("ctrl-shift-i", NoAction, Some(KEY_CONTEXT)),
    ]);
    find::bind(cx);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

impl Default for GridSize {
    fn default() -> GridSize {
        GridSize {
            cols: 120,
            rows: 40,
            cell_width: 8,
            cell_height: 17,
        }
    }
}

pub enum TerminalEvent {
    // The first output arrived; until then the pane shows "starting".
    Started,
    // The hold asked for with `hold` is over (see hold_left), or a key
    // ended it: the waking tab's last screen gives way to the live one
    // (ui/screens.rs).
    HoldEnded,
    // What the program is doing now, and where that was read when the
    // program didn't report it itself (kennel::signs).
    Activity(Activity, Option<Source>),
    // The program's first status report, when it says what the tab
    // already shows (idle, as every tab starts), so no Activity follows.
    // A tab woken to be continued waits for it (ui/turns.rs).
    FirstReport(Activity),
    // The program's own turn started or stopped waiting on you, which a
    // background agent waiting may leave the activity unchanged by
    // (ui/turns.rs's sync_mid_turn), and whether it waits now. It comes
    // after the Activity of the same change.
    Asks(bool),
    Exited { code: u32, last_lines: Vec<String> },
    // The element measured a new grid for this pane. The shell starts new
    // tabs at this size; a hidden tab measures its own when it comes into
    // view (came_into_view).
    GridChanged(GridSize),
    // A key you pressed, or a paste, reached the program. `edits` when it
    // changed the prompt (see edits_prompt); a queued message (queue.rs) is
    // taken back for those while the agent works, not for ctrl+o or arrows.
    Typed { edits: bool },
    // A click on a file, an image or a pasted image in the output.
    Open(Target),
    // A right click on a file path in the output, at that place in the
    // window: its menu (open it, who wrote it).
    FileMenu(Place, Point<Pixels>),
    // A keyboard hint was picked, or found nothing to label (hints.rs).
    Picked(hints::Picked),
    // New output had the text the tab is watched for (ui/watch.rs).
    Printed(Watching),
    // What a shell tab runs now changed (running.rs): a command's name, or
    // None back at the prompt.
    Running(Option<String>),
    // The program asked to put text on the clipboard (OSC 52). Whether it
    // goes there is the settings' call (ui/program_copy.rs).
    Copy(ProgramCopy),
    // A paste found only an image, and kennel knows no key the program
    // reads one with (a shell tab, or another agent CLI's).
    ImageRefused,
    // The terminal's modes were put back (reset_terminal), which may change
    // nothing on screen, so the window says it was done.
    Reset,
    // Why the program waits on you, as it said (OSC 7501's kind and msg),
    // each time that changed; None once it says nothing.
    Said(Option<Said>),
    // The command the tab's programs reported to resume themselves (OSC
    // 7577, resume.rs): the record to keep with the tab, or None when there
    // is none left.
    Resume(Option<Record>),
}

// What a paste sends, from what the clipboard holds.
#[derive(Debug, PartialEq, Eq)]
enum Pasted {
    Text(String),
    // An image and no text: the program reads the image off the clipboard
    // itself when it gets this key, as claude and codex do on ctrl+v. A
    // terminal has no way to hand it the image's bytes.
    Key(&'static [u8]),
    Refused,
    Nothing,
}

fn pasted(item: Option<&ClipboardItem>, image_key: Option<&'static [u8]>) -> Pasted {
    let Some(item) = item else {
        return Pasted::Nothing;
    };
    if let Some(text) = item.text() {
        return Pasted::Text(text);
    }
    let image = item
        .entries()
        .iter()
        .any(|entry| matches!(entry, ClipboardEntry::Image(_)));
    match (image, image_key) {
        (false, _) => Pasted::Nothing,
        (true, Some(key)) => Pasted::Key(key),
        (true, None) => Pasted::Refused,
    }
}

impl TerminalEvent {
    // What the program said it is doing, when it said so itself: a status
    // report, not a guess read from its output. A new tab's task held back
    // from its command line waits for the first of these (queue.rs).
    pub fn own_report(&self) -> Option<Activity> {
        match self {
            TerminalEvent::Activity(activity, None) | TerminalEvent::FirstReport(activity) => {
                Some(*activity)
            }
            _ => None,
        }
    }
}

// Whether a key's bytes change what sits in an agent's prompt: enter,
// shift+enter, backspace and its kin, delete, esc, ctrl+c, ctrl+u, ctrl+w.
// Text and pastes always do and arrive by another path.
fn edits_prompt(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        b"\r"
            | b"\x1b\r"
            | b"\x7f"
            | b"\x08"
            | b"\x1b\x7f"
            | b"\x1b[3~"
            | b"\x1b"
            | b"\x03"
            | b"\x15"
            | b"\x17"
    )
}

// What you typed into the prompt that hasn't been sent, as far as kennel
// can tell, for memory running low to leave the tab be (ui/tight.rs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Unsent {
    #[default]
    Nothing,
    Text,
    // Text with an @ or a /, where an agent may offer a file or a command
    // to complete, and enter takes the pick and leaves the text there.
    Completing,
}

// What sits in the prompt unsent after `bytes`. Text and pastes put it
// there; enter, ctrl+c and ctrl+u take it away, but the first enter after
// an @ or a / may only have taken a completion, so only the next one does.
// Other keys leave it as it was: the prompt's line can't be seen from
// here, so one backspaced empty still counts.
fn unsent_after(before: Unsent, bytes: &[u8], edits: bool) -> Unsent {
    match bytes {
        b"\r" if before == Unsent::Completing => Unsent::Text,
        b"\r" | b"\x03" | b"\x15" => Unsent::Nothing,
        _ if edits && !edits_prompt(bytes) => {
            let completes = bytes.iter().any(|&b| b == b'@' || b == b'/');
            match completes || before == Unsent::Completing {
                true => Unsent::Completing,
                false => Unsent::Text,
            }
        }
        _ => before,
    }
}

// What sits in the prompt unsent once the program's own turn went from
// `was` to `now`. A turn that starts in a program that reports its own
// status proves the prompt was sent, whatever enter took a completion
// or a bare key answered an approval. A guess read off the output proves
// nothing: typing echoes there too.
fn unsent_heard(before: Unsent, was: Activity, now: Activity, reports: bool) -> Unsent {
    match reports && was != Activity::Working && now == Activity::Working {
        true => Unsent::Nothing,
        false => before,
    }
}

// Whether a chunk of output ends a synchronized update. A marker split
// between two chunks is missed, and the quiet wait in hold_left covers it.
fn ends_sync(bytes: &[u8]) -> bool {
    bytes.windows(SYNC_END.len()).any(|w| w == SYNC_END)
}

// The rows of a screen with anything on them.
pub fn filled_rows(screen: &Screen) -> usize {
    (screen.last_lines(usize::MAX).iter())
        .filter(|line| !line.is_empty())
        .count()
}

// How much longer a waking tab's last screen stays over the live one, or
// None for no longer. `held` is how long it has stayed, `quiet` how long the
// program has printed nothing (None before its first output), `synced`
// whether a synchronized update just ended, `filled` the live rows with
// something on them and `enough` how many make it about as full as the old
// screen. The live screen takes over once a synchronized update ends with
// something drawn, or once it is full enough and has been quiet for
// HOLD_QUIET, and in any case after HOLD_AT_MOST: a start stuck before its
// first output (a keychain prompt, a slow MCP server) shows the live pane
// and its "Starting" then.
fn hold_left(
    held: Duration,
    quiet: Option<Duration>,
    synced: bool,
    filled: usize,
    enough: usize,
) -> Option<Duration> {
    let left = HOLD_AT_MOST
        .checked_sub(held)
        .filter(|left| !left.is_zero())?;
    let Some(quiet) = quiet else {
        return Some(left);
    };
    if synced && filled > 0 {
        return None;
    }
    if filled < enough {
        return Some(left);
    }
    let wait = HOLD_QUIET
        .checked_sub(quiet)
        .filter(|wait| !wait.is_zero())?;
    Some(wait.min(left))
}

// While a waking tab shows its last screen over this terminal: since when,
// the rows this one must fill to count as drawn, and the wait before the
// next look (see check_hold).
struct Hold {
    since: Instant,
    enough: usize,
    wait: Option<Task<()>>,
}

// The program as child_size.rs tells it a size: it redraws for each one,
// which its status reads as something kennel sent it (kennel::signs).
struct Program<'a> {
    pty: &'a Pty,
    status: &'a Reader,
}

impl child_size::Hears for Program<'_> {
    fn resize(&self, size: GridSize) {
        self.pty.resize(size);
        self.status.sent(Instant::now());
    }
}

pub struct TerminalView {
    screen: Screen,
    pty: Pty,
    colors: Colors,
    size: GridSize,
    focus: FocusHandle,
    started: bool,
    hold: Option<Hold>,
    // What you typed that the program hasn't been sent an enter for yet
    // (unsent_after), and what the program's own turn was doing when last
    // heard, for a turn starting to clear it (unsent_heard).
    unsent: Unsent,
    own: Activity,
    // A line to type once the program has printed something, so a shell
    // has read its rc files and a typeahead flush there can't eat it.
    typeahead: Option<Vec<u8>>,
    // The program's status reports, or the signs read when it makes none,
    // and the look again a turn needs once its output may have stopped
    // (see watch_quiet).
    status: Reader,
    // What the programs in a shell tab reported to resume them (resume.rs).
    resuming: resume::Resuming,
    quiet: Option<Task<()>>,
    // When the child last printed anything. An agent at work keeps drawing
    // its spinner, so output is a sign of life even without a status report.
    last_output: Instant,
    // Lines arrived below the view while it was scrolled back, held still
    // by alacritty, and you have not been back to the bottom since.
    news_below: bool,
    palette: Palette,
    // The theme the palette and colors came from, to notice when another
    // one is picked or the desktop switches between light and dark.
    theme: &'static str,
    // The settings every terminal shares (Look), the font built from them.
    look: Look,
    font: TermFont,
    metrics: Option<(f32, Metrics)>,
    // The cursor's blink, when the settings ask for it: whether it is in
    // its hidden half now, and the timer, which runs only while it blinks.
    // It blinks only while the pane has the keys in the window in front
    // (`has_keys`) and motion isn't reduced (`calm`, as last drawn).
    blink: Blink,
    blink_hidden: bool,
    blink_timer: Option<Task<()>>,
    has_keys: bool,
    calm: bool,
    geometry: Option<Geometry>,
    // An input method's composition, drawn at the cursor and not yet sent.
    composition: ime::Composition,
    // Where the IME popup goes. Claude hides the real cursor and draws its
    // own, so this keeps the last place the cursor was visible.
    ime_cell: (u16, u16),
    wheel: mouse::Wheel,
    // The scrollback's stretch past its ends under a trackpad, drawn by
    // the grid's cells only (the background and the scrollbar stay put),
    // and a wheel's lines still to glide through.
    band: Band,
    glide: i32,
    gliding: Option<Task<()>>,
    drag: Option<mouse::Drag>,
    // The button whose press went to the child, so its release does too.
    pressed: Option<u8>,
    last_motion: Option<(u16, u16)>,
    // The link under the pointer, underlined, and one pressed on: it opens
    // when the button comes up without the pointer having dragged.
    hover_link: Option<Link>,
    click_link: Option<mouse::LinkPress>,
    // Whether the tab runs an agent rather than a shell, so a plain click
    // opens a link even while it uses the mouse (spots::plain_opens).
    agent: bool,
    // Where the pointer is over the pane, so output can find what is under
    // it now; the card for a path resting there; what paths are relative to.
    pointer: Option<(Point<Pixels>, Modifiers)>,
    card: Option<spots::Card>,
    hover_memo: std::cell::RefCell<Option<spots::HoverMemo>>,
    // Paths under the pointer being looked up on disk, and the one task
    // doing it (see spots::Lookups).
    lookups: spots::Lookups,
    lookup: Option<Task<()>>,
    links: LinkContext,
    // What the child was last told about focus, so it hears each change once.
    focus_reported: Cell<bool>,
    // When anything but a focus report was last sent to the program: keys,
    // pastes, mouse reports and what kennel types for you.
    sent_at: Cell<Option<Instant>>,
    // The find bar while it is open, and the query it last had, offered
    // again when it reopens, with whether it matched case or read a regex.
    find: Option<find::FindBar>,
    last_query: String,
    find_mode: kennel::term::FindMode,
    // The keyboard hints while they are up, and the lookup of a path
    // picked from them.
    hints: Option<hints::Hints>,
    hint_lookup: Option<Task<()>>,
    bar: element::Bar,
    // Focus is watched in one window; kennel can close its window and open
    // a new one on the same tabs, and then it is watched again there.
    watching_focus: Option<(WindowId, [Subscription; 3])>,
    flush: Option<Task<()>>,
    // While another app is in front, output is drawn a few times a second
    // instead of on every chunk (`redraw`): the redraw waiting, if any.
    background: bool,
    slow_redraw: Option<Task<()>>,
    // How dropped files' paths are typed in, for the program in the tab.
    quoting: Quoting,
    // Whether the program in the tab sets what it prints in by a few
    // columns (claude), which a copy leaves out.
    indents: bool,
    image_key: Option<&'static [u8]>,
    // The size the program was told, and the wait before it hears a new
    // one, while one runs (see wait_for_child).
    child_size: ChildSize,
    child_wait: Option<Task<()>>,
    // The text new output is watched for, while a watch is set.
    watch: Option<Watch>,
    // In a shell tab, what runs in it now (running.rs), the read due or
    // under way, and when the last one ran.
    running: Option<String>,
    running_read: Option<Task<()>>,
    running_last: Option<Instant>,
    // What a screen reader reads, kept only while one is connected, with
    // the tab's name for it, and what tells it the view changed.
    reading: a11y::Reading,
    a11y_name: SharedString,
    _changes: Subscription,
    _pump: Task<()>,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TerminalView {
    // `listen` says which signs its status is read from when the program
    // doesn't report it (kennel::signs::Listen::of). `resumes` says the tab
    // keeps the reports of programs that say how to resume (resume.rs), so
    // its first process is given the token to sign them with.
    pub fn spawn(
        launch: &Launch,
        listen: Listen,
        resumes: bool,
        size: GridSize,
        colors: Colors,
        look: Look,
        cx: &mut App,
    ) -> Result<Entity<TerminalView>, String> {
        let (pty, events) = Pty::spawn(launch, size, resumes)?;
        let quoting = Quoting::of(platform::SYSTEM, &launch.program);
        Ok(cx.new(|cx| {
            let mut view = TerminalView::new(pty, events, listen, size, colors, look, cx);
            view.quoting = quoting;
            view
        }))
    }

    fn new(
        pty: Pty,
        events: Receiver<PtyEvent>,
        listen: Listen,
        size: GridSize,
        colors: Colors,
        look: Look,
        cx: &mut Context<TerminalView>,
    ) -> TerminalView {
        let mut screen = Screen::new(size.cols, size.rows);
        screen.set_cell_px(size.cell_width, size.cell_height);
        screen.configure(look.scrollback, look.cursor);
        let pump = cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                let batch = take_batch(first, &events);
                if this.update(cx, |this, cx| this.handle(batch, cx)).is_err() {
                    break;
                }
                if !events.is_empty() {
                    cx.background_executor().timer(FLOOD_PAUSE).await;
                }
            }
        });
        let changes = cx.observe_self(|this, _| this.reading.changed());
        let mut status = Reader::new(listen);
        if let Some(token) = pty.token() {
            status.set_token(token);
        }
        TerminalView {
            screen,
            pty,
            colors,
            size,
            focus: cx.focus_handle(),
            started: false,
            hold: None,
            unsent: Unsent::Nothing,
            own: Activity::Idle,
            typeahead: None,
            status,
            resuming: resume::Resuming::default(),
            quiet: None,
            last_output: Instant::now(),
            news_below: false,
            palette: Palette::new(&theme::tokens(cx).terminal),
            theme: theme::tokens(cx).id,
            look,
            font: TermFont::new(look.size, look.line_height),
            metrics: None,
            blink: Blink::default(),
            blink_hidden: false,
            blink_timer: None,
            has_keys: false,
            calm: false,
            geometry: None,
            composition: ime::Composition::default(),
            ime_cell: (0, 0),
            wheel: mouse::Wheel::default(),
            band: Band::default(),
            glide: 0,
            gliding: None,
            drag: None,
            pressed: None,
            last_motion: None,
            hover_link: None,
            click_link: None,
            agent: listen != Listen::Notices,
            pointer: None,
            card: None,
            hover_memo: Default::default(),
            lookups: Default::default(),
            lookup: None,
            links: LinkContext::default(),
            focus_reported: Cell::new(false),
            sent_at: Cell::new(None),
            find: None,
            last_query: String::new(),
            find_mode: Default::default(),
            hints: None,
            hint_lookup: None,
            bar: element::Bar::default(),
            watching_focus: None,
            flush: None,
            background: false,
            slow_redraw: None,
            quoting: Quoting::Posix,
            indents: false,
            image_key: None,
            child_size: ChildSize::new(size),
            child_wait: None,
            watch: None,
            running: None,
            running_read: None,
            running_last: None,
            reading: a11y::Reading::default(),
            a11y_name: SharedString::default(),
            _changes: changes,
            _pump: pump,
        }
    }

    // Watches new output for the text (ui/watch.rs), or stops with None.
    // The text the screen already shows never counts.
    pub fn set_watch(&mut self, watching: Option<Watching>) {
        self.watch = watching.map(Watch::new);
    }

    // On each chunk only while a watch is set, so it costs nothing else. A
    // watch for one match ends with it.
    fn watch_output(&mut self, bytes: &[u8], now: Instant, cx: &mut Context<TerminalView>) {
        if self.watch.is_none() {
            return;
        }
        let echo = self.status.echoing(now);
        if let Some(watching) = watch::read(&mut self.watch, bytes, echo, now) {
            cx.emit(TerminalEvent::Printed(watching));
        }
    }

    // In a shell tab, reads what runs in it a moment after output, unless
    // a read is due already (running.rs). Output is the only thing that
    // starts one, so a quiet tab reads nothing.
    fn read_running(&mut self, now: Instant, cx: &mut Context<TerminalView>) {
        if self.agent || self.running_read.is_some() {
            return;
        }
        let Some(pid) = self.pty.pid() else {
            return;
        };
        let wait = running::next_read(now, self.running_last) - now;
        self.running_read = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let read = cx.background_executor().spawn(async move {
                platform::process::foreground(pid).and_then(|args| running::name(&args))
            });
            let named = read.await;
            let _ = this.update(cx, |this, cx| {
                this.running_read = None;
                this.running_last = Some(Instant::now());
                if this.running != named {
                    this.running = named.clone();
                    cx.emit(TerminalEvent::Running(named));
                }
            });
        }));
    }

    // Set for a claude tab: copies leave out the indentation its layout
    // adds (kennel::text::clean_copy).
    pub fn set_indents(&mut self, indents: bool) {
        self.indents = indents;
    }

    // Set for a claude or codex tab: the key it reads a pasted image with
    // (platform::image_paste_key).
    pub fn set_image_key(&mut self, key: Option<&'static [u8]>) {
        self.image_key = key;
    }

    // Dropped paths are quoted for `program`, when the one the tab started
    // only hands over to it (sh starting an editor, then the shell).
    pub fn quote_for(&mut self, program: &str) {
        self.quoting = Quoting::of(platform::SYSTEM, program);
    }

    // What a copy takes from the selection: trailing spaces gone from every
    // line, and in a claude tab its layout's indentation too.
    fn copy_text(&self) -> Option<String> {
        self.screen.copy_text(self.indents)
    }

    pub fn write(&self, bytes: Vec<u8>) {
        self.sent_at.set(Some(Instant::now()));
        self.send(bytes);
    }

    fn send(&self, bytes: Vec<u8>) {
        self.status.sent(Instant::now());
        self.pty.send(bytes);
    }

    // When the program was last sent anything that could change what it
    // does (write), None when nothing was since it started.
    pub fn sent_at(&self) -> Option<Instant> {
        self.sent_at.get()
    }

    // What the screen shows now, as a screen file (see kennel::still).
    pub fn still(&self) -> Vec<u8> {
        kennel::still::capture(&self.screen)
    }

    // The lines this tab printed that the picker's search inside lists
    // (see printed_in in ui/picker.rs).
    pub fn find_first(&self, query: &mut RegexSearch, cap: usize) -> Vec<Found> {
        self.screen.find_first(query, cap)
    }

    // Types `bytes` once the program is up (see typeahead).
    pub fn write_once_started(&mut self, bytes: Vec<u8>) {
        if self.started {
            self.write(bytes);
        } else {
            self.typeahead = Some(bytes);
        }
    }

    pub fn pid(&self) -> Option<u32> {
        self.pty.pid()
    }

    pub fn last_output(&self) -> Instant {
        self.last_output
    }

    pub fn unsent(&self) -> bool {
        self.unsent != Unsent::Nothing
    }

    // Whether the program has said what it is doing at all (ui/turns.rs).
    pub fn reported(&self) -> bool {
        self.status.reported()
    }

    // Whether the program's own turn waits on you, not only a background
    // agent of it (ui/turns.rs).
    pub fn asks(&self) -> bool {
        self.status.asks()
    }

    // What the program's own turn is doing, apart from its background
    // agents (ui/answer.rs).
    pub fn own_turn(&self) -> Activity {
        self.status.own()
    }

    // How the program's own turn last ended, as it reported (ui/tabs.rs).
    pub fn ended(&self) -> Option<Ended> {
        self.status.ended()
    }

    // Whether lines have arrived below the view since you scrolled back.
    pub fn news_below(&self) -> bool {
        self.news_below && self.screen.scrolled() > 0
    }

    pub fn scroll_to_bottom(&mut self, cx: &mut Context<TerminalView>) {
        self.screen.scroll_to_bottom();
        self.news_below = false;
        cx.notify();
    }

    // A tab coming into view: its next draw measures the pane and its
    // program hears that size at once. Hidden tabs are left at their size
    // while the window is resized, so their programs don't redraw unseen.
    pub fn came_into_view(&mut self, cx: &mut Context<TerminalView>) {
        self.child_size.shown();
        cx.notify();
    }

    // The settings changed, or the family (metrics::set_family). A new
    // font is measured on the next paint, which refits the grid and so
    // resizes the child to match.
    pub fn set_look(&mut self, look: Look, cx: &mut Context<TerminalView>) {
        if !self.font.matches(&look) {
            self.font = TermFont::new(look.size, look.line_height);
            self.metrics = None;
        }
        if (look.scrollback, look.cursor) != (self.look.scrollback, self.look.cursor) {
            self.screen.configure(look.scrollback, look.cursor);
            // A shorter scrollback drops lines the find bar's matches were on.
            self.find_after_resize();
        }
        let blink = look.blink != self.look.blink;
        self.look = look;
        if blink {
            self.wake_blink(cx);
        }
        cx.notify();
    }

    // A key, focus or the setting changed: the cursor shows at once, and
    // blinks from now while it should, with one timer for as long as it
    // does (blink.rs).
    fn wake_blink(&mut self, cx: &mut Context<TerminalView>) {
        self.blink_hidden = false;
        if !self.look.blink || !self.has_keys || self.calm {
            self.blink.stop();
            self.blink_timer = None;
            return;
        }
        self.blink.wake(Instant::now());
        if self.blink_timer.is_some() {
            return;
        }
        self.blink_timer = Some(cx.spawn(async |this, cx| {
            loop {
                cx.background_executor().timer(blink::HALF).await;
                let going = this.update(cx, |this, cx| {
                    let hidden = !this.blink.shown(Instant::now());
                    if hidden != this.blink_hidden {
                        this.blink_hidden = hidden;
                        cx.notify();
                    }
                    let going = this.blink.blinking();
                    if !going {
                        this.blink_timer = None;
                    }
                    going
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        }));
    }

    // Whether the cursor is drawn now: not in a blink's hidden half.
    fn cursor_shown(&self) -> bool {
        !self.blink_hidden
    }

    pub fn scroll(&mut self, lines: i32, cx: &mut Context<TerminalView>) {
        self.screen.scroll(lines);
        self.caught_up();
        // Other text is under a resting pointer now.
        self.hover_after_output(cx);
        cx.notify();
    }

    // Back at the bottom, everything that arrived has been seen.
    fn caught_up(&mut self) {
        if self.screen.scrolled() == 0 {
            self.news_below = false;
        }
    }

    // Output landed while the view stood `before` lines back. Scrolled back,
    // alacritty raises the offset by the lines output pushes up, to hold the
    // view still, so a rise means news below; a line redrawn in place, like
    // a spinner or a status line, pushes nothing.
    fn note_news(&mut self, before: usize) {
        if before > 0 && self.screen.scrolled() > before {
            self.news_below = true;
        }
    }

    // The pane reports its own focus and the window's to the child. The
    // shell can call this too; a state the child already has is not resent.
    pub fn report_focus(&self, focused: bool) {
        if self.focus_reported.replace(focused) != focused && self.screen.modes().focus {
            self.send(if focused { b"\x1b[I" } else { b"\x1b[O" }.to_vec());
        }
    }

    // The window closed while the program goes on. The find bar's input
    // belongs to that window, so the bar closes and keeps its query for
    // next time; the next window watches focus anew.
    pub fn window_closed(&mut self, cx: &mut Context<TerminalView>) {
        self.drop_find(cx);
        self.watching_focus = None;
        self.report_focus(false);
    }

    // The grid takes the size at once; the program hears it when
    // child_size.rs says it may, which is asked on every draw so a tab that
    // just came into view is told even at the size it already had.
    fn set_size(&mut self, size: GridSize, cx: &mut Context<TerminalView>) -> bool {
        let changed = size != self.size;
        if changed {
            self.size = size;
            self.screen.resize(size.cols, size.rows);
            self.screen.set_cell_px(size.cell_width, size.cell_height);
        }
        let program = Program {
            pty: &self.pty,
            status: &self.status,
        };
        if let Some(wait) = self.child_size.changed(&program, size, Instant::now()) {
            self.wait_for_child(wait, cx);
        }
        if !changed {
            return false;
        }
        self.drag = None;
        // A hidden tab is resized with the open one, and what it knew of
        // the pointer and its cells is from the old grid until it paints.
        self.geometry = None;
        self.pointer = None;
        self.hover_link = None;
        self.card = None;
        *self.hover_memo.borrow_mut() = None;
        self.lookups.left();
        self.find_after_resize();
        true
    }

    // The program heard a size too recently to hear another yet. One task
    // runs per drag, waking at most every child_size::GAP, and ends once the
    // program has the last size.
    fn wait_for_child(&mut self, wait: Duration, cx: &mut Context<TerminalView>) {
        self.child_wait = Some(cx.spawn(async move |this, cx| {
            let mut wait = wait;
            loop {
                cx.background_executor().timer(wait).await;
                let more = this.update(cx, |this, _| {
                    let program = Program {
                        pty: &this.pty,
                        status: &this.status,
                    };
                    this.child_size.wake(&program, Instant::now())
                });
                match more {
                    Ok(Some(left)) => wait = left,
                    _ => break,
                }
            }
        }));
    }

    // Called by the element before it lays out the grid: measures the font,
    // fits the grid to the bounds and resizes the child when that changed.
    // Steps the band to this frame and returns how far the cells are
    // drawn from where they scrolled to, asking for the next frame only
    // while it springs back.
    fn step_band(&mut self, height: Pixels, window: &mut Window) -> Pixels {
        self.band.set_extent(f32::from(height));
        if self.calm {
            self.band.still();
        }
        self.band.frame(Instant::now());
        if self.band.moving() {
            window.request_animation_frame();
        }
        gpui_kit::px(self.band.shift())
    }

    fn prepare(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<TerminalView>,
    ) -> Geometry {
        let tokens = theme::tokens(cx);
        // An accent of your own can change the selection, nothing else here.
        if tokens.id != self.theme || tokens.terminal.selection_bg != self.palette.selection_bg {
            self.theme = tokens.id;
            self.palette = Palette::new(&tokens.terminal);
            self.colors = tokens.terminal.query;
        }
        let scale = window.scale_factor();
        let metrics = match self.metrics {
            Some((at, metrics)) if at == scale => metrics,
            _ => {
                let metrics = Metrics::measure(window, &self.font);
                self.metrics = Some((scale, metrics));
                metrics
            }
        };
        let size = metrics.size(bounds.size, scale);
        let (cols, rows) = (size.cols, size.rows);
        if self.set_size(size, cx) {
            cx.emit(TerminalEvent::GridChanged(size));
            // The text was read for the old size, before this frame
            // resized the grid: read it again on the next one.
            if window.is_a11y_active() {
                self.reading.changed();
                cx.notify();
            }
        }
        // Before the grid paints its matches: output or a resize, maybe
        // while another tab showed, may have moved them.
        self.refresh_find(cx);
        self.refresh_hints(self.focus.is_focused(window), cx);
        if let Some(cell) = self.screen.cursor() {
            self.ime_cell = cell;
        }
        let snap = |v: Pixels| (v * scale).round() / scale;
        let geometry = Geometry {
            origin: point(
                snap(bounds.origin.x + px(PAD_X)),
                snap(bounds.origin.y + px(PAD_Y)),
            ),
            metrics,
            cols,
            rows,
        };
        self.geometry = Some(geometry);
        self.reading.shared.place.set(Some(a11y::Cells {
            origin: geometry.origin,
            cell_w: metrics.cell_w,
            line_h: metrics.line_h,
            scale,
        }));
        geometry
    }

    fn focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window) && window.is_window_active()
    }

    fn watch_focus(&mut self, window: &mut Window, cx: &mut Context<TerminalView>) {
        let id = window.window_handle().window_id();
        if self.watching_focus.as_ref().is_some_and(|(w, _)| *w == id) {
            return;
        }
        let changed = |this: &mut TerminalView, window: &mut Window, cx: &mut Context<_>| {
            this.report_focus(this.focused(window));
            // Back in front, what came in meanwhile shows at once.
            this.background = !window.is_window_active();
            this.slow_redraw = None;
            // A dialog or another window took the keys: the card would
            // float over it.
            this.card = None;
            // Another tab, a dialog or anything else took the keys mid-drag:
            // the release may never reach this pane (a hidden tab stops
            // painting), so autoscroll would go on scrolling it. The
            // selection ends there, as a release would end it.
            if this.drag.is_some() && !this.focus.is_focused(window) {
                this.end_drag(cx);
            }
            // A composition left here would hold back the keys the input
            // method passes on once the pane is back (ime.rs, abandon).
            if !this.focus.is_focused(window) {
                this.composition.abandon();
            }
            cx.notify();
        };
        self.watching_focus = Some((
            id,
            [
                cx.on_focus(&self.focus, window, changed),
                cx.on_blur(&self.focus, window, changed),
                cx.observe_window_activation(window, changed),
            ],
        ));
    }

    fn handle(&mut self, batch: Vec<PtyEvent>, cx: &mut Context<TerminalView>) {
        let mark = self.scroll_mark();
        for event in batch {
            match event {
                PtyEvent::Output(bytes) => self.output(&bytes, cx),
                PtyEvent::Exited(code) => {
                    self.resume_over();
                    let last_lines = self.screen.last_lines(8);
                    cx.emit(TerminalEvent::Exited { code, last_lines });
                }
            }
        }
        self.find_after_output(mark);
        self.bar_after_output(mark);
        self.hover_after_output(cx);
        self.schedule_flush(cx);
        // A synchronized update shows nothing new until it ends.
        if self.screen.sync_deadline().is_none() {
            self.redraw(cx);
        }
    }

    // Draws new output: at once while kennel is the app in front, else at
    // most every BACKGROUND_FRAME, so an agent's spinner in a window you
    // aren't using doesn't cost a frame per character.
    fn redraw(&mut self, cx: &mut Context<TerminalView>) {
        if !self.background {
            cx.notify();
            return;
        }
        if self.slow_redraw.is_some() {
            return;
        }
        self.slow_redraw = Some(cx.spawn(async |this, cx| {
            cx.background_executor().timer(BACKGROUND_FRAME).await;
            let _ = this.update(cx, |this, cx| {
                this.slow_redraw = None;
                cx.notify();
            });
        }));
    }

    fn output(&mut self, bytes: &[u8], cx: &mut Context<TerminalView>) {
        // The text under the pointer may have moved; the next move finds it.
        self.hover_link = None;
        self.stale_hover();
        let now = Instant::now();
        self.last_output = now;
        let before = self.screen.scrolled();
        let reply = self.screen.feed(bytes, &self.colors);
        self.note_news(before);
        self.pty.send(reply);
        let bells = self.screen.take_bells();
        // Read before the status hears it, which may move `poked`.
        self.watch_output(bytes, now, cx);
        self.read_running(now, cx);
        let told = self.status.output(bytes, bells, now);
        self.heard(told, cx);
        self.read_resumes(cx);
        if let Some(copy) = self.screen.take_copy() {
            cx.emit(TerminalEvent::Copy(copy));
        }
        self.watch_quiet(cx);
        if !self.started {
            self.started = true;
            if let Some(line) = self.typeahead.take() {
                self.write(line);
            }
            cx.emit(TerminalEvent::Started);
        }
        if self.hold.is_some() {
            let synced = ends_sync(bytes) && self.screen.sync_deadline().is_none();
            self.check_hold(synced, cx);
        }
    }

    // A waking tab shows its last screen over this one (ui/screens.rs)
    // until TerminalEvent::HoldEnded. `enough` is how many rows that
    // screen had drawn on.
    pub fn hold(&mut self, enough: usize, cx: &mut Context<TerminalView>) {
        let enough = enough.min(usize::from(self.size.rows) / 2).max(1);
        self.hold = Some(Hold {
            since: Instant::now(),
            enough,
            wait: None,
        });
        self.check_hold(false, cx);
    }

    // The hold ended on kennel's side (a click, the tab asking you
    // something, keep screens turned off), which knows already.
    pub fn let_go(&mut self) {
        self.hold = None;
    }

    fn end_hold(&mut self, cx: &mut Context<TerminalView>) {
        if self.hold.take().is_some() {
            cx.emit(TerminalEvent::HoldEnded);
        }
    }

    // On each chunk while held, and when the last wait is up: over, or
    // wait again. One wait at a time, and none once the hold is over.
    fn check_hold(&mut self, synced: bool, cx: &mut Context<TerminalView>) {
        let Some(hold) = &self.hold else {
            return;
        };
        let quiet = self.started.then(|| self.last_output.elapsed());
        let filled = filled_rows(&self.screen);
        let Some(wait) = hold_left(hold.since.elapsed(), quiet, synced, filled, hold.enough) else {
            self.end_hold(cx);
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| this.check_hold(false, cx));
        });
        if let Some(hold) = &mut self.hold {
            hold.wait = Some(task);
        }
    }

    // The Reader tells each change once, of the activity or of where it
    // was read, and the program's first report even when it changed nothing.
    fn heard(&mut self, told: Option<Told>, cx: &mut Context<TerminalView>) {
        let own = self.status.own();
        self.unsent = unsent_heard(self.unsent, self.own, own, self.status.reported());
        self.own = own;
        if let Some((activity, source)) = told {
            cx.emit(TerminalEvent::Activity(activity, source));
        }
        if let Some(activity) = self.status.take_first_report() {
            cx.emit(TerminalEvent::FirstReport(activity));
        }
        if let Some(asks) = self.status.take_asks() {
            cx.emit(TerminalEvent::Asks(asks));
        }
        if let Some(said) = self.status.take_said() {
            cx.emit(TerminalEvent::Said(said));
        }
    }

    // You typed or clicked in the program, or kennel typed your message: a
    // bell's call is answered.
    pub(super) fn answered(&mut self, cx: &mut Context<TerminalView>) {
        let told = self.status.typed(Instant::now());
        self.heard(told, cx);
    }

    // While the signs say the program works, one look when its output would
    // have been quiet long enough to end the turn, and another after that
    // if it went on. Nothing waits while it doesn't work.
    fn watch_quiet(&mut self, cx: &mut Context<TerminalView>) {
        let Some(at) = self.status.deadline() else {
            self.quiet = None;
            return;
        };
        if self.quiet.is_some() {
            return;
        }
        self.quiet = Some(cx.spawn(async move |this, cx| {
            let wait = at.saturating_duration_since(Instant::now());
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                this.quiet = None;
                let told = this.status.check(Instant::now());
                this.heard(told, cx);
                this.watch_quiet(cx);
            });
        }));
    }

    // Inside a synchronized update the screen holds its frame until the end
    // marker; if that never comes, this shows the frame at the deadline.
    fn schedule_flush(&mut self, cx: &mut Context<TerminalView>) {
        let Some(at) = self.screen.sync_deadline() else {
            self.flush = None;
            return;
        };
        let wait = at.saturating_duration_since(Instant::now());
        self.flush = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                // The held back output lands now.
                let mark = this.scroll_mark();
                this.screen.flush();
                this.note_news(mark.0);
                this.find_after_output(mark);
                this.bar_after_output(mark);
                // A frame whose end marker never came counts as ended.
                this.check_hold(true, cx);
                cx.notify();
            });
        }));
    }

    // A key you press, or a paste. While a waking tab still shows its last
    // screen it is not sent: you were answering that old screen (a "1. Yes"
    // left on it, say), and the new program would take it into its prompt,
    // where an enter would send it as a paid turn. Forwarding it once the
    // live screen is in is no safer, since you pressed it without seeing
    // that screen. So it only brings the live screen in, and the next one
    // goes through.
    fn typed(&mut self, bytes: Vec<u8>, edits: bool, cx: &mut Context<TerminalView>) {
        if self.hold.is_some() {
            self.end_hold(cx);
            cx.notify();
            return;
        }
        self.input(bytes, edits, cx);
    }

    // Anything typed or pasted jumps back to the live screen. Text kennel
    // types for you (type_text) ends a hold and goes through: you chose it
    // in a dialog, not on the old screen.
    fn input(&mut self, bytes: Vec<u8>, edits: bool, cx: &mut Context<TerminalView>) {
        self.end_hold(cx);
        self.screen.clear_selection();
        self.unsent = unsent_after(self.unsent, &bytes, edits);
        self.write(bytes);
        self.wake_blink(cx);
        self.answered(cx);
        self.scroll_to_bottom(cx);
        cx.emit(TerminalEvent::Typed { edits });
    }

    // A key pressed at this terminal that a dialog opening that moment
    // caught (ui/pick_up.rs), typed here as if it had come straight here:
    // text as its characters, other keys encoded as key_down would.
    pub fn type_key(&mut self, keystroke: &Keystroke, cx: &mut Context<TerminalView>) {
        let option = cx.try_global::<OptionAsMeta>().copied().unwrap_or_default();
        let press = input::read(
            keystroke,
            false,
            platform::SYSTEM,
            option,
            platform::input::alt_sides,
        );
        let bytes = match press {
            input::Press::Text => keystroke.key_char.clone().map(String::into_bytes),
            input::Press::Key(keystroke) => input::key_bytes(&keystroke, self.screen.modes()),
        };
        if let Some(bytes) = bytes {
            let edits = edits_prompt(&bytes);
            self.typed(bytes, edits, cx);
        }
    }

    // A message kennel types in for you (queue.rs): pasted, then enter a
    // moment later. Claude reads a paste and an enter that arrive together
    // as a new line inside the paste, not as sending it.
    pub fn send_message(&mut self, text: &str, cx: &mut Context<TerminalView>) {
        let bytes = crate::queue::paste(text, self.screen.modes().bracketed_paste);
        self.write(bytes);
        self.answered(cx);
        self.scroll_to_bottom(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEND_AFTER).await;
            let _ = this.update(cx, |this, _| this.write(b"\r".to_vec()));
        })
        .detach();
    }

    // Keys kennel presses for you, like the brake's esc (brake.rs). They
    // reach the program as typed, but count as nobody's typing: no Typed
    // event follows.
    pub fn press(&mut self, bytes: &[u8]) {
        self.write(bytes.to_vec());
    }

    // The bottom of the screen as text, for what an agent said last.
    pub fn last_lines(&self, n: usize) -> Vec<String> {
        self.screen.last_lines(n)
    }

    // Text kennel types into the agent's prompt for you to send, like the
    // question "Who wrote this?" offers: no enter after it.
    pub fn type_text(&mut self, text: &str, cx: &mut Context<TerminalView>) {
        let bytes = crate::queue::paste(text, self.screen.modes().bracketed_paste);
        self.input(bytes, true, cx);
    }

    fn paste_text(&mut self, text: &str, cx: &mut Context<TerminalView>) {
        let bytes = keys::paste(text, self.screen.modes().bracketed_paste);
        self.typed(bytes, true, cx);
    }

    // Files dropped on the pane arrive as their paths, pasted like
    // ctrl+shift+v would, so claude and codex see a path they can attach
    // (an image, an @ file) and a shell sees words it can use. Returns how
    // many were left out for having control characters in their names.
    pub fn paste_paths(&mut self, paths: &[PathBuf], cx: &mut Context<TerminalView>) -> usize {
        let (text, skipped) = dropped(paths, self.quoting);
        if !text.is_empty() {
            self.paste_text(&text, cx);
        }
        skipped
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<TerminalView>) {
        if self.hints_key(&event.keystroke, cx) {
            cx.stop_propagation();
            return;
        }
        let option = cx.try_global::<OptionAsMeta>().copied().unwrap_or_default();
        let press = input::read(
            &event.keystroke,
            event.prefer_character_input,
            platform::SYSTEM,
            option,
            platform::input::alt_sides,
        );
        let input::Press::Key(keystroke) = press else {
            return;
        };
        if self.composing() {
            return;
        }
        let modes = self.screen.modes();
        if let Some(pages) = input::scrollback(&keystroke)
            && !modes.alt_screen
        {
            let page = i32::from(self.size.rows.saturating_sub(1)).max(1);
            cx.stop_propagation();
            self.scroll(pages * page, cx);
            return;
        }
        if input::is_ctrl_c(&keystroke)
            && platform::ctrl_c(platform::SYSTEM, self.selected()) == platform::Console::Copy
        {
            cx.stop_propagation();
            self.copy_and_clear(cx);
            return;
        }
        if let Some(bytes) = input::key_bytes(&keystroke, modes) {
            cx.stop_propagation();
            let edits = edits_prompt(&bytes);
            self.typed(bytes, edits, cx);
        }
    }

    // Whether any text is selected for a copy to take. A click leaves an
    // empty selection behind, which doesn't count.
    fn selected(&self) -> bool {
        self.copy_text().is_some_and(|text| !text.is_empty())
    }

    fn copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<TerminalView>) {
        if let Some(text) = self.copy_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    // As Windows' terminals copy with ctrl+c or a right click: the
    // selection goes, so the next ctrl+c reaches the program.
    fn copy_and_clear(&mut self, cx: &mut Context<TerminalView>) {
        if let Some(text) = self.copy_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        self.screen.clear_selection();
        cx.notify();
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<TerminalView>) {
        self.paste_clipboard(cx);
    }

    // Text pastes; an image alone presses the key the agent reads one off
    // the clipboard with, or says it can't (pasted).
    fn paste_clipboard(&mut self, cx: &mut Context<TerminalView>) {
        match pasted(cx.read_from_clipboard().as_ref(), self.image_key) {
            Pasted::Text(text) => self.paste_text(&text, cx),
            Pasted::Key(key) => self.typed(key.to_vec(), true, cx),
            Pasted::Refused => cx.emit(TerminalEvent::ImageRefused),
            Pasted::Nothing => {}
        }
    }

    // Whether select all, clear and the line keys act on the terminal now.
    // The find field sits inside the terminal's context, and on Linux its
    // text field binds ctrl+backspace but not ctrl+shift+backspace, so
    // those keys reach here from it too: they would erase the prompt the
    // user typed, out of sight, so there they do nothing. Hints showing
    // close first, as any key that isn't a label closes them.
    fn takes_terminal_key(&mut self, window: &Window, cx: &mut Context<TerminalView>) -> bool {
        if self.find_has_focus(window, cx) {
            return false;
        }
        if self.hints.take().is_some() {
            cx.notify();
        }
        true
    }

    // Selected for the copy key; any typing lets go of it, as a click does.
    // A waking tab's last screen goes first, so what is selected is what
    // shows, and what the copy key copies.
    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<TerminalView>) {
        if !self.takes_terminal_key(window, cx) {
            return;
        }
        self.end_hold(cx);
        self.screen.select_all();
        cx.notify();
    }

    // A waking tab's last screen goes first, so what is cleared is the live
    // one under it (see Screen::clear).
    fn clear_screen(
        &mut self,
        _: &ClearScreen,
        window: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        if !self.takes_terminal_key(window, cx) {
            return;
        }
        self.end_hold(cx);
        self.screen.clear();
        self.news_below = false;
        cx.notify();
    }

    fn reset_key(
        &mut self,
        _: &ResetTerminal,
        window: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        if !self.takes_terminal_key(window, cx) {
            return;
        }
        self.reset_terminal(cx);
    }

    // For a tab a program left stuck in its modes (see Screen::reset_modes),
    // from the key or the tab's menu. The program goes on running and hears
    // nothing of it. A waking tab's last screen goes first, so what is reset
    // is the live one under it.
    pub fn reset_terminal(&mut self, cx: &mut Context<TerminalView>) {
        self.end_hold(cx);
        self.screen.reset_modes();
        cx.emit(TerminalEvent::Reset);
        cx.notify();
    }

    fn edit(&mut self, edit: input::Edit, window: &Window, cx: &mut Context<TerminalView>) {
        if !self.takes_terminal_key(window, cx) {
            return;
        }
        let bytes = input::edit_bytes(edit, self.screen.modes());
        let edits = edits_prompt(&bytes);
        self.typed(bytes, edits, cx);
    }

    fn line_start(&mut self, _: &LineStart, window: &mut Window, cx: &mut Context<TerminalView>) {
        self.edit(input::Edit::LineStart, window, cx);
    }

    fn line_end(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<TerminalView>) {
        self.edit(input::Edit::LineEnd, window, cx);
    }

    fn word_back(&mut self, _: &WordBack, window: &mut Window, cx: &mut Context<TerminalView>) {
        self.edit(input::Edit::WordBack, window, cx);
    }

    fn word_forward(
        &mut self,
        _: &WordForward,
        window: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        self.edit(input::Edit::WordForward, window, cx);
    }

    fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        window: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        self.edit(input::Edit::DeleteToLineStart, window, cx);
    }

    // What a screen reader hears the terminal called: "proj, Claude".
    pub fn set_a11y_name(&mut self, name: SharedString) {
        self.a11y_name = name;
    }

    // The screen's text for a screen reader, read again only if the view
    // changed since, and not more often than a11y::READ_EVERY: a change
    // that comes sooner is read when the wait is over. Nothing while no
    // screen reader is connected.
    fn screen_text(
        &mut self,
        window: &Window,
        cx: &mut Context<TerminalView>,
    ) -> Option<Rc<a11y::ScreenText>> {
        let screen = &self.screen;
        let (text, redraw) = self
            .reading
            .frame(window.is_a11y_active(), Instant::now(), || {
                a11y::read(screen)
            });
        if let Some(wait) = redraw {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.reading.waited();
                    cx.notify();
                });
            })
            .detach();
        }
        text
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TerminalView>) -> impl IntoElement {
        self.watch_focus(window, cx);
        // Focus coming or going redraws (watch_focus), and so does reduce
        // motion changing: the blink starts or stops with them.
        let (has_keys, calm) = (self.focused(window), motion::calm(window, cx));
        if (has_keys, calm) != (self.has_keys, self.calm) {
            (self.has_keys, self.calm) = (has_keys, calm);
            self.wake_blink(cx);
        }
        let text = self.screen_text(window, cx);
        let shared = self.reading.shared.clone();
        // The find bar is the terminal's sibling, not its child: keys typed
        // into it must never bubble up to the terminal and on to the program.
        let terminal = div()
            .id("terminal")
            .role(Role::Terminal)
            .aria_label(self.a11y_name.clone())
            .when_some(text, |el, text| {
                el.a11y_synthetic_children(move |builder| shared.push(&text, builder))
            })
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(TerminalView::key_down))
            .on_action(cx.listener(TerminalView::copy))
            .on_action(cx.listener(TerminalView::paste))
            .on_action(cx.listener(TerminalView::select_all))
            // The Mac's Edit menu runs a text field's copy, paste and
            // select all (platform/macos/window.rs), which are the
            // terminal's own here.
            .on_action(cx.listener(|this, _: &field::Copy, window, cx| {
                this.copy(&CopySelection, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &field::Paste, window, cx| this.paste(&Paste, window, cx)),
            )
            .on_action(cx.listener(|this, _: &field::SelectAll, window, cx| {
                this.select_all(&SelectAll, window, cx)
            }))
            .on_action(cx.listener(TerminalView::clear_screen))
            .on_action(cx.listener(TerminalView::reset_key))
            .on_action(cx.listener(TerminalView::line_start))
            .on_action(cx.listener(TerminalView::line_end))
            .on_action(cx.listener(TerminalView::word_back))
            .on_action(cx.listener(TerminalView::word_forward))
            .on_action(cx.listener(TerminalView::delete_to_line_start))
            .on_action(cx.listener(TerminalView::open_find))
            .on_action(cx.listener(TerminalView::show_hints))
            .child(TermElement::new(cx.entity()));
        div()
            .relative()
            .size_full()
            .child(terminal)
            .children(self.render_find(window, cx))
            .children(self.render_card(window, cx))
            .children(self.render_hints(cx))
    }
}

fn take_batch(first: PtyEvent, events: &Receiver<PtyEvent>) -> Vec<PtyEvent> {
    let mut bytes = event_len(&first);
    let mut batch = vec![first];
    while bytes < BATCH_BYTES {
        let Ok(next) = events.try_recv() else {
            break;
        };
        bytes += event_len(&next);
        batch.push(next);
    }
    batch
}

fn event_len(event: &PtyEvent) -> usize {
    match event {
        PtyEvent::Output(bytes) => bytes.len(),
        PtyEvent::Exited(_) => 0,
    }
}

// How the program in a tab wants a path quoted when it is typed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quoting {
    // sh, bash, zsh: single quotes (see quote).
    Posix,
    // fish: single quotes too, but it reads `\'` and `\\` inside them as
    // escapes, so each backslash and quote takes one (see quote_fish).
    Fish,
    // PowerShell: single quotes too, but a quote inside is doubled.
    PowerShell,
    // nushell: single quotes, which it reads with no escapes, where double
    // quotes would take `\U` in `C:\Users` for one.
    Nu,
    // cmd.exe, and claude and codex on Windows: double quotes, as Windows
    // Terminal pastes a dropped file. Windows refuses `"` in a file name.
    Cmd,
}

impl Quoting {
    // By the program's name. fish, PowerShell and nushell get their own
    // on every system, since each reads a POSIX quoted name its own way and
    // a name made for that can end the quotes early. On Linux and the Mac
    // everything else gets what a unix shell reads; on Windows a POSIX
    // shell (Git Bash, MSYS) does too, and everything else, cmd and the
    // agents, double quotes.
    pub fn of(system: System, program: &str) -> Quoting {
        let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
        let name = name.to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        match name {
            "fish" => Quoting::Fish,
            "pwsh" | "powershell" => Quoting::PowerShell,
            "nu" => Quoting::Nu,
            "sh" | "bash" | "zsh" | "dash" => Quoting::Posix,
            _ if system == System::Windows => Quoting::Cmd,
            _ => Quoting::Posix,
        }
    }

    // `path` as one word this program reads back as it is, or None when no
    // quoting it reads can hold it.
    pub fn quote(self, path: &Path) -> Option<String> {
        match self {
            Quoting::Posix => quote(path),
            Quoting::Fish => quote_fish(path),
            Quoting::PowerShell => quote_powershell(path),
            Quoting::Nu => quote_nu(path),
            Quoting::Cmd => quote_cmd(path),
        }
    }
}

// Dropped paths as a shell would want them typed: each quoted only when it
// has to be, one space between them and one after, so the next drop or
// word doesn't run into the last path. Also says how many paths it left out.
fn dropped(paths: &[PathBuf], quoting: Quoting) -> (String, usize) {
    let mut text = String::new();
    let mut skipped = 0;
    for path in paths {
        match quoting.quote(path) {
            Some(quoted) => {
                text.push_str(&quoted);
                text.push(' ');
            }
            None => skipped += 1,
        }
    }
    (text, skipped)
}

// Single quotes keep everything as it is, spaces and $ included; a quote
// inside closes them, adds an escaped quote and opens them again. Letters
// of any script are plain words to a shell. `~` and `=` are not left bare:
// at the start of a word zsh and bash would expand them.
//
// A name with control characters in it gets None. Without bracketed paste
// the line editor reads those as keys even inside quotes (ctrl+u wipes the
// line, a newline runs it), and a file's name is whatever whoever made it
// chose, so a downloaded file could type a command of its own.
fn quote(path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    if text.chars().any(char::is_control) {
        return None;
    }
    let plain = |c: char| c.is_alphanumeric() || "/._-+,:@%".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        return Some(text.into_owned());
    }
    Some(format!("'{}'", text.replace('\'', r"'\''")))
}

// fish ends single quotes only at a quote no backslash escapes, and reads
// `\\` there as one backslash, so POSIX quoting would let a name like
// `a\';rm x;#` run `rm x`. Escaping both inside the quotes keeps any name
// whole. Bare, fish also reads `%self` and `{}`, so `%` is not left bare.
fn quote_fish(path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    if text.chars().any(char::is_control) {
        return None;
    }
    let plain = |c: char| c.is_alphanumeric() || "/._-+,:@".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        return Some(text.into_owned());
    }
    let escaped = text.replace('\\', r"\\").replace('\'', r"\'");
    Some(format!("'{escaped}'"))
}

// PowerShell reads nothing inside single quotes but the quote itself, which
// it takes doubled, and it counts the curly quotes as quotes too. Bare,
// besides `$` and backticks it splits on commas and reads @, #, {} and ()
// at the start of a word, so only plain names go unquoted.
fn quote_powershell(path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    if text.chars().any(char::is_control) {
        return None;
    }
    let plain = |c: char| c.is_alphanumeric() || r"\/:._-".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        return Some(text.into_owned());
    }
    let mut quoted = String::from("'");
    for c in text.chars() {
        if matches!(c, '\'' | '‘' | '’' | '‚' | '‛') {
            quoted.push(c);
        }
        quoted.push(c);
    }
    quoted.push('\'');
    Some(quoted)
}

// nushell reads nothing inside single quotes, but they can't hold a quote;
// a name with one goes in a raw string, r#'…'#, with as many #s as it
// takes for the name not to end it early. Bare, it reads $, (), [], {},
// commas and more, so as for PowerShell only plain names go unquoted.
fn quote_nu(path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    if text.chars().any(char::is_control) {
        return None;
    }
    let plain = |c: char| c.is_alphanumeric() || r"\/:._-".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        return Some(text.into_owned());
    }
    if !text.contains('\'') {
        return Some(format!("'{text}'"));
    }
    let mut hashes = String::from("#");
    while text.contains(&format!("'{hashes}")) {
        hashes.push('#');
    }
    Some(format!("r{hashes}'{text}'{hashes}"))
}

// Double quotes when the name has a space or a character cmd treats as an
// operator or separator, the same list cmd's own file name completion
// quotes for. `%` still expands inside them, which nothing typed can stop,
// though cmd leaves a name that is no variable as it is.
fn quote_cmd(path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    if text.chars().any(|c| c.is_control() || c == '"') {
        return None;
    }
    let special = |c: char| c.is_whitespace() || "&()[]{}^=;!'+,`~<>|".contains(c);
    if !text.is_empty() && !text.chars().any(special) {
        return Some(text.into_owned());
    }
    Some(format!("\"{text}\""))
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui's own test attribute would come with it.
    use super::TerminalEvent as Event;
    use super::{ClipboardItem, Image, ImageFormat, Pasted, pasted};
    use super::{
        Duration, HOLD_AT_MOST, HOLD_QUIET, Path, PathBuf, Quoting, System, Unsent, dropped,
        edits_prompt, ends_sync, filled_rows, hold_left, quote, unsent_after, unsent_heard,
    };
    use kennel::signs::Source;
    use kennel::term::{Activity, Colors, Rgb, Screen};

    #[test]
    fn an_image_only_clipboard_presses_the_agents_image_key() {
        let image = ClipboardItem::from(Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]));
        assert_eq!(pasted(Some(&image), Some(b"\x16")), Pasted::Key(b"\x16"));
        assert_eq!(pasted(Some(&image), None), Pasted::Refused);
        let text = ClipboardItem::new_string("hi".into());
        assert_eq!(
            pasted(Some(&text), Some(b"\x16")),
            Pasted::Text("hi".into())
        );
        assert_eq!(pasted(None, Some(b"\x16")), Pasted::Nothing);
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn only_what_the_program_reports_itself_lets_a_held_task_in() {
        let idle = Activity::Idle;
        assert_eq!(Event::FirstReport(idle).own_report(), Some(idle));
        assert_eq!(Event::Activity(idle, None).own_report(), Some(idle));
        assert_eq!(
            Event::Activity(Activity::Working, None).own_report(),
            Some(Activity::Working)
        );
        // Read off the screen or a bell, it may be a CLI still starting.
        for source in [Source::Output, Source::Bell, Source::Notice] {
            assert_eq!(Event::Activity(idle, Some(source)).own_report(), None);
        }
        assert_eq!(Event::Started.own_report(), None);
        assert_eq!(Event::Typed { edits: true }.own_report(), None);
    }

    #[test]
    fn a_stuck_start_shows_the_live_pane_after_the_cap() {
        // Nothing printed: wait out the cap, then let go.
        assert_eq!(hold_left(ms(0), None, false, 0, 10), Some(HOLD_AT_MOST));
        assert_eq!(hold_left(ms(1000), None, false, 0, 10), Some(ms(1500)));
        assert_eq!(hold_left(HOLD_AT_MOST, None, false, 0, 10), None);
        // Still printing and still short of the old screen, the cap holds.
        assert_eq!(hold_left(ms(3000), Some(ms(0)), false, 2, 10), None);
    }

    #[test]
    fn a_half_drawn_screen_keeps_the_old_one_through_a_pause() {
        // Claude's banner, then 424 ms of nothing: not enough rows yet, so
        // the old screen stays until more comes or the cap.
        assert_eq!(
            hold_left(ms(400), Some(ms(424)), false, 4, 10),
            Some(ms(2100))
        );
        assert_eq!(
            hold_left(ms(400), Some(ms(5000)), false, 4, 10),
            Some(ms(2100))
        );
    }

    #[test]
    fn a_full_enough_screen_takes_over_once_quiet() {
        assert_eq!(
            hold_left(ms(800), Some(ms(0)), false, 10, 10),
            Some(HOLD_QUIET)
        );
        assert_eq!(
            hold_left(ms(800), Some(ms(500)), false, 12, 10),
            Some(ms(200))
        );
        assert_eq!(hold_left(ms(800), Some(HOLD_QUIET), false, 10, 10), None);
        // Never past the cap, even mid-wait.
        assert_eq!(
            hold_left(ms(2400), Some(ms(0)), false, 10, 10),
            Some(ms(100))
        );
    }

    #[test]
    fn a_synchronized_update_ending_with_something_drawn_takes_over_at_once() {
        assert_eq!(hold_left(ms(300), Some(ms(0)), true, 1, 10), None);
        // An empty one (a clear) says nothing yet.
        assert_eq!(hold_left(ms(300), Some(ms(0)), true, 0, 10), Some(ms(2200)));
    }

    #[test]
    fn rows_count_as_filled_when_anything_is_on_them() {
        let mut screen = Screen::new(20, 6);
        let black = Rgb { r: 0, g: 0, b: 0 };
        let colors = Colors {
            fg: black,
            bg: black,
        };
        assert_eq!(filled_rows(&screen), 0);
        screen.feed(b"one\r\n\r\nthree\r\n   \r\nfive", &colors);
        assert_eq!(filled_rows(&screen), 3);
    }

    #[test]
    fn a_first_screen_is_whole_once_its_synchronized_update_ends() {
        assert!(ends_sync(b"\x1b[?2026h\x1b[2Jhello\x1b[?2026l"));
        assert!(ends_sync(b"\x1b[?2026l"));
        // The start alone, plain text, or the end split in two say nothing.
        assert!(!ends_sync(b"\x1b[?2026hhello"));
        assert!(!ends_sync(b"hello"));
        assert!(!ends_sync(b"\x1b[?20"));
        assert!(!ends_sync(b""));
    }

    #[test]
    fn text_typed_stays_unsent_until_enter_or_a_cleared_line() {
        let mut unsent = Unsent::Nothing;
        for (bytes, edits, then) in [
            // An arrow or ctrl+o on an empty prompt types nothing.
            (&b"\x1b[A"[..], false, false),
            (b"fix the", true, true),
            // Backspace, arrows and esc leave it there: the line can't be
            // seen from here, so it still counts.
            (b"\x7f", true, true),
            (b"\x1b[D", false, true),
            (b"\x1b", true, true),
            (b"\r", true, false),
            (b"\x1b[200~a paste\x1b[201~", true, true),
            (b"\x15", true, false),
            (b"y", true, true),
            (b"\x03", true, false),
            // Enter after an @ or a / may have only taken a completion,
            // the text still there: the next enter sends it.
            (b"look at @src", true, true),
            (b"\r", true, true),
            (b" again", true, true),
            (b"\r", true, false),
            (b"/", true, true),
            (b"co", true, true),
            (b"\r", true, true),
            (b"\x15", true, false),
        ] {
            unsent = unsent_after(unsent, bytes, edits);
            assert_eq!(unsent != Unsent::Nothing, then, "{bytes:?}");
        }
    }

    #[test]
    fn a_turn_the_program_reports_starting_means_the_prompt_was_sent() {
        use Activity::{Blocked, Idle, Working};
        // Enter after a path took the prompt, and claude started the turn.
        let unsent = unsent_after(Unsent::Nothing, b"fix desktop/src/x.rs", true);
        let unsent = unsent_after(unsent, b"\r", true);
        assert_eq!(unsent, Unsent::Text);
        assert_eq!(unsent_heard(unsent, Idle, Working, true), Unsent::Nothing);
        // A bare 1 answered an approval, and the turn goes on.
        let unsent = unsent_after(Unsent::Nothing, b"1", true);
        assert_eq!(
            unsent_heard(unsent, Blocked, Working, true),
            Unsent::Nothing
        );
        // A draft typed while it works stays, as does one whose turn ends.
        for (was, now) in [(Working, Working), (Working, Idle), (Idle, Blocked)] {
            assert_eq!(unsent_heard(Unsent::Text, was, now, true), Unsent::Text);
        }
        // Working read off the output may be your own typing echoed.
        assert_eq!(
            unsent_heard(Unsent::Text, Idle, Working, false),
            Unsent::Text
        );
    }

    #[test]
    fn only_editing_keys_count_as_typing() {
        for bytes in [&b"\r"[..], b"\x1b\r", b"\x7f", b"\x1b", b"\x03", b"\x15"] {
            assert!(edits_prompt(bytes), "{bytes:?}");
        }
        // ctrl+o, shift+tab, arrows, ctrl+r and ctrl+t leave the prompt be.
        for bytes in [
            &b"\x0f"[..],
            b"\x1b[Z",
            b"\x1b[A",
            b"\x1bOB",
            b"\x12",
            b"\x14",
        ] {
            assert!(!edits_prompt(bytes), "{bytes:?}");
        }
    }

    #[test]
    fn dropped_paths_are_quoted_only_when_needed() {
        let paths: Vec<PathBuf> = [
            "/home/me/shot.png",
            "/home/me/My Shots/day 1.png",
            "/tmp/it's here",
            "/tmp/$HOME `x` *.rs",
            "/tmp/naïve/日本",
            "/tmp/~me=x",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(
            dropped(&paths, Quoting::Posix),
            (
                concat!(
                    "/home/me/shot.png ",
                    "'/home/me/My Shots/day 1.png' ",
                    r"'/tmp/it'\''s here' ",
                    "'/tmp/$HOME `x` *.rs' ",
                    "/tmp/naïve/日本 ",
                    "'/tmp/~me=x' ",
                )
                .to_string(),
                0
            )
        );
        assert_eq!(quote(Path::new("")).as_deref(), Some("''"));
    }

    // A name made so POSIX quotes end early in fish: `\'` there is a quote
    // that doesn't close them, and `;touch` would run.
    #[test]
    fn fish_reads_a_dropped_name_whole() {
        let paths = [PathBuf::from(r"/r/a\';touch ~/pwned;#.rs")];
        assert_eq!(
            dropped(&paths, Quoting::Fish).0,
            r"'/r/a\\\';touch ~/pwned;#.rs' "
        );
        assert_eq!(
            dropped(&[PathBuf::from(r"\\server\share\it's")], Quoting::Fish).0,
            r"'\\\\server\\share\\it\'s' "
        );
        assert_eq!(
            dropped(&[PathBuf::from("/tmp/%self/{a,b}")], Quoting::Fish).0,
            "'/tmp/%self/{a,b}' "
        );
        assert_eq!(
            dropped(&[PathBuf::from("/tmp/ok.rs")], Quoting::Fish).0,
            "/tmp/ok.rs "
        );
        assert_eq!(dropped(&[PathBuf::from("/a\nb")], Quoting::Fish).1, 1);
    }

    #[test]
    fn names_with_control_characters_are_not_pasted() {
        // ctrl+u, a newline, escape, delete: each would act as a key.
        for name in ["/a\nb", "/x\x15\nrm -rf ~\n", "/a\x1b[31mb", "/a\x7fb"] {
            assert_eq!(quote(Path::new(name)), None, "{name:?}");
        }
        let paths: Vec<PathBuf> = ["/ok.png", "/x\x15\nrm -rf ~\n", "/also ok"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(
            dropped(&paths, Quoting::Posix),
            ("/ok.png '/also ok' ".to_string(), 1)
        );
        for quoting in [
            Quoting::Fish,
            Quoting::PowerShell,
            Quoting::Nu,
            Quoting::Cmd,
        ] {
            assert_eq!(dropped(&paths, quoting).1, 1, "{quoting:?}");
        }
    }

    #[test]
    fn each_shell_gets_quotes_it_reads() {
        let of = Quoting::of;
        for program in ["/bin/zsh", "bash", "claude", "codex", "cmd.exe"] {
            assert_eq!(of(System::Linux, program), Quoting::Posix, "{program}");
            assert_eq!(of(System::Mac, program), Quoting::Posix, "{program}");
        }
        for system in [System::Linux, System::Mac, System::Windows] {
            assert_eq!(of(system, "/usr/bin/fish"), Quoting::Fish);
            assert_eq!(of(system, "/opt/homebrew/bin/fish"), Quoting::Fish);
            assert_eq!(of(system, "/usr/bin/pwsh"), Quoting::PowerShell);
            assert_eq!(of(system, "nu"), Quoting::Nu);
        }
        assert_eq!(
            of(System::Windows, r"C:\msys64\usr\bin\fish.exe"),
            Quoting::Fish
        );
        let windows = |program| of(System::Windows, program);
        assert_eq!(
            windows(r"C:\Program Files\PowerShell\7\pwsh.exe"),
            Quoting::PowerShell
        );
        assert_eq!(windows("powershell.exe"), Quoting::PowerShell);
        assert_eq!(windows("PWSH.EXE"), Quoting::PowerShell);
        assert_eq!(windows(r"C:\Program Files\nu\bin\nu.exe"), Quoting::Nu);
        assert_eq!(
            windows(r"C:\Program Files\Git\bin\bash.exe"),
            Quoting::Posix
        );
        assert_eq!(windows(r"C:\Windows\system32\cmd.exe"), Quoting::Cmd);
        assert_eq!(windows(r"C:\Users\me\.local\bin\claude.exe"), Quoting::Cmd);
        assert_eq!(
            windows(r"C:\Users\me\AppData\Roaming\npm\codex.cmd"),
            Quoting::Cmd
        );
    }

    #[test]
    fn windows_paths_are_quoted_for_cmd_and_powershell() {
        let paths: Vec<PathBuf> = [
            r"C:\Users\me\shot.png",
            r"C:\Users\me\My Shots\day 1.png",
            r"C:\tmp\it's here",
            r"C:\tmp\a&b",
            r"C:\tmp\$HOME,x",
            r"C:\tmp\naïve\日本",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(
            dropped(&paths, Quoting::Cmd).0,
            concat!(
                r"C:\Users\me\shot.png ",
                r#""C:\Users\me\My Shots\day 1.png" "#,
                r#""C:\tmp\it's here" "#,
                r#""C:\tmp\a&b" "#,
                r#""C:\tmp\$HOME,x" "#,
                r"C:\tmp\naïve\日本 ",
            )
        );
        assert_eq!(
            dropped(&paths, Quoting::PowerShell).0,
            concat!(
                r"C:\Users\me\shot.png ",
                r"'C:\Users\me\My Shots\day 1.png' ",
                r"'C:\tmp\it''s here' ",
                r"'C:\tmp\a&b' ",
                r"'C:\tmp\$HOME,x' ",
                r"C:\tmp\naïve\日本 ",
            )
        );
        assert_eq!(
            dropped(&[PathBuf::from("C:\\tmp\\it’s")], Quoting::PowerShell).0,
            "'C:\\tmp\\it’’s' "
        );
        assert_eq!(
            dropped(&paths, Quoting::Nu).0,
            concat!(
                r"C:\Users\me\shot.png ",
                r"'C:\Users\me\My Shots\day 1.png' ",
                r"r#'C:\tmp\it's here'# ",
                r"'C:\tmp\a&b' ",
                r"'C:\tmp\$HOME,x' ",
                r"C:\tmp\naïve\日本 ",
            )
        );
        assert_eq!(
            dropped(&[PathBuf::from(r"C:\tmp\a'#b")], Quoting::Nu).0,
            r"r##'C:\tmp\a'#b'## "
        );
        // Windows refuses a quote in a name; one that has it anyway is left out.
        assert_eq!(dropped(&[PathBuf::from("a\"b")], Quoting::Cmd).1, 1);
    }
}
