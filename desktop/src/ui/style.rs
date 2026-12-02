// The numbers the design is built from: spacing, radii, control heights, type
// and motion. Views take them from here instead of writing their own, so the
// whole app keeps one rhythm.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui_kit::*;

use super::theme::mono;

// The interface size from settings, as a factor of the sizes below: 1.0 is
// the app as designed. One number for the whole window, read while drawing,
// so it lives here and not on each view. Stored as the f32's bits.
static SCALE: AtomicU32 = AtomicU32::new(f32::to_bits(1.));

pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

pub fn set_scale(scale: f32) {
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

// A size from the design, in pixels at the interface size. Views and the
// terminal import this px in place of gpui's (`use super::style::px;`), so
// every number in them grows and shrinks together and stays a whole design
// on screen. GPUI snaps what it paints to device pixels, so a fractional
// size still draws crisp. The window's own size and place stay gpui's.
pub fn px(design: f32) -> Pixels {
    gpui_kit::px(design * scale())
}

// The other way, for a length laid out on screen worked on with the
// numbers here, or kept to be drawn again through px: back to design
// pixels, so it isn't scaled twice.
pub fn design(length: Pixels) -> f32 {
    f32::from(length) / scale()
}

// A divider's thickness: one pixel at every interface size, like the
// borders, which a scaled 1.5 px would draw one or two pixels wide by
// where it falls.
pub fn hairline() -> Pixels {
    gpui_kit::px(1.)
}

// The screen's device pixels per logical pixel (2 on a Retina screen, 1.25
// on a Windows screen at 125%), kept beside SCALE for stroke. Set with the
// rem size, as the window renders.
static DEVICE: AtomicU32 = AtomicU32::new(f32::to_bits(1.));

pub fn device() -> f32 {
    f32::from_bits(DEVICE.load(Ordering::Relaxed))
}

// A ring or an edge thicker than a hairline, like a status ring's 1.5 px:
// a whole number of device pixels, at least one, so it draws the same width
// all the way round instead of blurring where it falls between pixels.
pub fn stroke(design: f32) -> Pixels {
    gpui_kit::px(stroke_at(design, scale(), device()))
}

// The same in logical pixels, from the interface size and the device scale.
fn stroke_at(design: f32, scale: f32, device: f32) -> f32 {
    let device = if device > 0. { device } else { 1. };
    (design * scale * device).round().max(1.) / device
}

// GPUI's own sizes in rems, gpui-component's input line height among them,
// grow with the rest. Set by the window's root view as it renders, before
// anything in it is laid out.
pub fn fit_rem(window: &mut Window) {
    DEVICE.store(window.scale_factor().to_bits(), Ordering::Relaxed);
    window.set_rem_size(px(16.));
}

// Spacing, on a 4 px grid with a few 2 px steps for tight spots. Inside a
// control (icon to label) 6, between sibling controls 8, between a label and
// its description 2, between groups 16, between sections 24.
pub const S2: f32 = 2.;
pub const S4: f32 = 4.;
pub const S6: f32 = 6.;
pub const S8: f32 = 8.;
pub const S10: f32 = 10.;
pub const S12: f32 = 12.;
pub const S16: f32 = 16.;
pub const S20: f32 = 20.;
pub const S24: f32 = 24.;
pub const S32: f32 = 32.;
pub const S40: f32 = 40.;

// Radii, concentric: an outer radius is the inner one plus the padding
// between them. Keycaps and chips; buttons, inputs and rows; the segmented
// control around its 6 px thumbs; menus, popovers and toasts; dialogs and the
// palettes.
pub const R_XS: f32 = 4.;
// The ends of thin bars: the list bar, a day's bar. Progress bars are
// round at either end (R_PILL) at any height.
pub const R_BAR: f32 = 2.;
pub const R_SM: f32 = 6.;
pub const R_SEGMENT: f32 = 8.;
pub const R_MD: f32 = 10.;
pub const R_LG: f32 = 12.;
// Menus and popovers, a step under a dialog's 12.
pub const R_POPOVER: f32 = 8.;
// A field that holds more than one line: a pill would cut its corners off.
pub const R_AREA: f32 = 8.;
// A key chip: one combo in a soft-cornered chip, rounder than a box but
// not a pill, so a column of them reads as keys rather than tags.
pub const R_KEYCAP: f32 = R_XS;
// The box of a checkbox.
pub const R_CHECK: f32 = 3.;
// Chips, badges, counts and progress bars are pills: a radius past half of
// any of their heights. Buttons, fields and segments are rounded rectangles
// (R_SM), as on the desktop; pills read as a phone's controls.
pub const R_PILL: f32 = 999.;
// The pane area is an island on the window's chrome: this much of the
// chrome shows round it (and between it and the docked sidebar, where the
// gap is the sidebar's resize handle), and its corners round this much.
pub const ISLAND_GAP: f32 = 6.;
pub const R_PANE: f32 = R_MD;

// Control heights: the four steps of a button (controls::Size), the
// smallest for a toggle inside a field, the small one for chrome (the
// sidebar, the pane's header, chips), the medium one in dialogs, popovers,
// rows and forms, and the large one on the pane's cards.
pub const H_CTRL_XS: f32 = 22.;
pub const H_CTRL_SM: f32 = 28.;
pub const H_CTRL_MD: f32 = 32.;
pub const H_CTRL_LG: f32 = 36.;
// The old names of the large and medium steps, until every caller says which.
pub const H_BUTTON: f32 = H_CTRL_LG;
pub const H_BUTTON_MD: f32 = H_CTRL_MD;
pub const H_ICON_BUTTON: f32 = H_CTRL_SM;
// A field is as tall as a medium button, so the two sit side by side.
pub const H_INPUT: f32 = H_CTRL_MD;
// A field's text inside its frame's 1 px edge.
pub const H_INPUT_INNER: f32 = H_INPUT - 2.;
pub const H_SEARCH: f32 = 48.;
pub const H_KEYCAP: f32 = 18.;
// A toggle inside a 32 px field, as find's "Aa": 5 px clear of its edge.
pub const H_FIELD_TOGGLE: f32 = H_CTRL_XS;
pub const H_BADGE: f32 = 20.;
pub const H_SEGMENTED: f32 = H_CTRL_MD;
pub const H_SEGMENT: f32 = H_CTRL_SM;
// A sidebar tab row: one line, or two with Settings › Tabs › "Show a
// second line on tab rows" (the mini window's rows always have two).
pub const H_TAB_ROW_ONE: f32 = 36.;
pub const H_TAB_ROW: f32 = 52.;
pub const H_FOLDER_ROW: f32 = 32.;
// A palette's or sheet's list row: one line of 14 px text.
pub const H_LIST_ROW: f32 = 36.;
pub const H_HIT_ROW: f32 = 60.;
// A row of a palette the keys drive (the quick switcher, the session
// picker): a little taller than a sheet's, so the accent bar on the row
// the keys are on has room round its 14 px line.
pub const H_PALETTE_ROW: f32 = 40.;
// Undo's timeline: a copy's row, two lines as tall as a two-line tab row;
// the column of copies; and the dot each copy has on its time axis.
pub const H_MOMENT_ROW: f32 = H_TAB_ROW;
pub const W_MOMENTS: f32 = 300.;
pub const MOMENT_DOT: f32 = 6.;
// The dot on the show sidebar button while a tab waits on you, and the
// ring of the header's color round it that sets it off the icon.
pub const BADGE_DOT: f32 = 6.;
pub const BADGE_DOT_RING: f32 = 1.5;
pub const H_MENU_ITEM: f32 = 32.;
// A line of a menu: as tall as the system's own menus' lines.
pub const H_MENU_LINE: f32 = crate::platform::window::MENU_LINE;
// A settings row: a 14 px label over a 13 px line, with room round both.
pub const H_SETTING_ROW: f32 = 60.;
// The corners of a card of settings rows, a step under a dialog's.
pub const R_CARD: f32 = 10.;
pub const H_SECTION: f32 = 28.;
// A list row's height in controls::row, unless the caller passes its own.
pub const H_ROW: f32 = 34.;
// The pane's and the sidebar's header: a large control's height, so a
// 28 px icon button sits in it with 4 px above and below.
pub const H_PANE_HEADER: f32 = H_CTRL_LG;
// A one-line toast: its 20 px line with 12 px above and below.
pub const H_TOAST: f32 = 44.;
// The bottom of a palette or list sheet with its key hints, and the taller
// one of a sheet whose footer holds buttons.
pub const H_FOOTER: f32 = 40.;
pub const H_FOOTER_ACTIONS: f32 = 56.;
// The most a question shows of quoted text, a tab's task, before it scrolls.
pub const H_QUOTED: f32 = 160.;
// One day's bar in the library's usage view: its track's height and
// width. A day is a thin column, so thirty of them still fit by a name.
pub const H_DAY_BAR: f32 = 14.;
// A usage limit's bar in the usage popover: short and thick, on the line
// with its name, figure and reset time.
pub const H_BAR: f32 = 6.;
// The usage popover: a menu bar panel's width.
pub const W_USAGE: f32 = 332.;
// A limit's line in the usage popover, and its columns: the name ("Fable
// weekly"), the figure ("100%") and the time to its reset ("23h 59m").
pub const H_LIMIT_ROW: f32 = 24.;
pub const W_LIMIT_NAME: f32 = 84.;
pub const W_LIMIT_FIGURE: f32 = 36.;
pub const W_LIMIT_RESET: f32 = 52.;
pub const W_DAY_BAR: f32 = 4.;
// A switch: a 16 px knob in a 20 px track, 2 px clear all round, so it
// reads beside 14 px text the way a desktop's own does.
pub const SWITCH_W: f32 = 36.;
pub const SWITCH_H: f32 = 20.;
pub const SWITCH_KNOB: f32 = 16.;
// Where a row's text starts, everywhere a row meets an edge.
pub const INSET_X: f32 = 12.;
// A settings row's field (the editor's command, what undo leaves out) and
// the pop-up button and its list for a choice of many (the terminal font).
pub const W_SETTING_FIELD: f32 = 300.;
pub const W_POPUP: f32 = 200.;
// How tall a pop-up button's list grows before it scrolls.
pub const H_POPUP_LIST: f32 = 320.;
// Overlay widths, three in all: dialogs (confirm, an agent, environment,
// pick up, new tab); the palettes (picker, switcher, inbox); and the sheets
// (help, settings, timeline, race, who wrote this, the library). Every sheet
// shares one frame: it starts TOP_SHEET of the window's height down, and
// one that fills it (settings, the library, who wrote this, the timeline) is H_SHEET tall
// at most and SHEET_VIEWPORT of the window in a short one. So going from
// one to another that it links to, the top edge stays where it was.
pub const W_DIALOG: f32 = 520.;
// A question with two answers (confirm) is narrower than a dialog of fields.
pub const W_CONFIRM: f32 = 440.;
// A dialog's padding: 24 px at its sides, 20 above its title and under its
// buttons, 20 between the title block and the first field and between
// fields (FIELD_GAP), and 24 above the buttons.
pub const DIALOG_X: f32 = 24.;
pub const DIALOG_Y: f32 = 20.;
pub const DIALOG_GAP: f32 = 24.;
// The narrowest a dialog's button is, so a one-word answer ("Quit",
// "Stay") is a button to aim at, not a word with an edge.
pub const W_DIALOG_BUTTON: f32 = 88.;
// Between one field of a dialog (its label and box) and the next.
pub const FIELD_GAP: f32 = 20.;
// What a dialog's row of switches is: a 36 px row, a step taller than a
// field, so the switch has air round it.
pub const H_SWITCH_ROW: f32 = H_CTRL_LG;
pub const W_PALETTE: f32 = 680.;
pub const W_SHEET: f32 = 960.;
pub const H_SHEET: f32 = 720.;
// The narrowest pane the docked sidebar leaves: about 60 columns, room for
// claude's or codex's screen without wrapping it to pieces.
pub const MIN_PANE: f32 = 480.;
pub const TOP_SHEET: f32 = 0.07;
// The palettes (picker, switcher, inbox, workspaces, accounts) hang a tenth
// of the way down, where the eye already is.
pub const TOP_PALETTE: f32 = 0.10;
pub const SHEET_VIEWPORT: f32 = 0.86;
// How wide an empty state's line runs before it wraps, and the line of a
// notice that fills the window (another kennel has the tabs).
pub const W_EMPTY_LINE: f32 = 400.;
pub const W_NOTICE_LINE: f32 = 480.;
// The mini window (ui/mini.rs): its width, its header, a row (a name over
// what it waits on, 14 and 13 px), and room for this many rows before its
// list scrolls.
pub const W_MINI: f32 = 320.;
pub const H_MINI_HEADER: f32 = 36.;
pub const H_MINI_ROW: f32 = 48.;
pub const MINI_ROWS: f32 = 5.;
// A peek at a tab (ui/glance.rs): the share of the pane its card may take
// each way, and the narrowest it gets however small the screen it shows.
pub const PEEK_SHARE: f32 = 0.72;
pub const W_PEEK_MIN: f32 = 320.;

// Its height: its one-pixel edge above and below, the header, then the
// rows with the list's padding under them and the gaps between. The header
// and the list share one plane, with no line between them.
pub fn mini_height() -> f32 {
    2. + H_MINI_HEADER + S4 + MINI_ROWS * H_MINI_ROW + (MINI_ROWS - 1.) * S2
}

// Icon sizes, one per context. ICON in buttons, rows, menus, fields and
// segments. ICON_SM for chevrons, the close on a chip or a toast, and marks
// beside small text. ICON_XS inside a keycap, a checkbox or a status glyph,
// like the spinner's arc. ICON_LG leading
// a header, the sidebar's top and bottom bars or a toast, and the spinner while a list loads. ICON_EMPTY
// over an empty state's title.
pub const ICON: f32 = 16.;
pub const ICON_SM: f32 = 14.;
pub const ICON_XS: f32 = 12.;
pub const ICON_LG: f32 = 18.;
pub const ICON_EMPTY: f32 = 32.;
// The soft round well an empty state's icon sits in.
pub const EMPTY_WELL: f32 = 64.;

// A control that can't be used yet is the control itself at this strength,
// never a tint of its own: a button, a switch, a menu line, a box.
pub const DISABLED: f32 = 0.5;

// A tab's memory is worth a place on its row from this much on.
pub const MEMORY_WORTH_SHOWING: u64 = 300 * 1024 * 1024;
// The pane's header names it from this much on; below, its path's tooltip
// says it. An agent CLI often holds a few hundred MB at rest, which the
// header said all the time.
pub const MEMORY_HIGH: u64 = 1024 * 1024 * 1024;

// Motion is for news and for what moves under your hand. Menus, popovers,
// dialogs, palettes, sheets, the find bar and tooltips have none: they open
// and close in one frame, as a desktop's own do, and so do hover and
// selection. What does move, in spring responses in seconds, critically
// damped: the sidebar, row glides, a folder's rows coming out from under
// its header and going back under it, and chevrons opening and closing; a
// new row or line fading in; toasts fading and rising in; every fade out;
// the switch knob's and a segmented thumb's short slide, and a drag's drop
// line gliding from gap to gap. Under reduced motion each one cuts.
pub const OPEN: f32 = 0.26;
pub const CLOSE: f32 = 0.2;
pub const FADE: f32 = 0.14;
pub const ENTER: f32 = 0.2;
pub const RISE: f32 = 0.24;
pub const EXIT: f32 = 0.1;
pub const KNOB: f32 = 0.16;
// The getting started list's tick pops in on a spring that overshoots a
// little, then settles: the one bounce in the app, for a lesson learned.
pub const TICK: f32 = 0.22;
pub const TICK_DAMPING: f32 = 0.62;
// Scrolling, as the system's does (ui/scroll.rs). A trackpad pulling a
// list past its end meets more resistance the further it goes, BAND of
// the way at first and never more than the list's own height; let go, or
// hit the end with momentum, and it springs back in BOUNCE, critically
// damped, from no faster than BOUNCE_SPEED pixels a second. A wheel's
// notch glides there instead of jumping, most of the way in three GLIDEs.
pub const BAND: f32 = 0.55;
pub const BOUNCE: f32 = 0.4;
pub const BOUNCE_SPEED: f32 = 3000.;
pub const GLIDE: f32 = 0.045;
// A segmented control's thumb gliding to a new choice: short, as the switch
// knob's, so it is there before the pointer leaves.
pub const SLIDE: f32 = KNOB;
// Hover fills change in the frame the pointer arrives, on every control
// alike, and a press draws nothing of its own: gpui draws them with no
// transition, and a fade on each would ask for frames whenever the pointer
// moved. What the pointer
// does wait for is a tooltip: most of them, then the status glyphs, which
// people hover to read.
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(800);
// Once one tooltip has shown, the next opens at once while it is up and for
// this long after it went, so running the pointer along a row of buttons
// reads each in turn, as native toolbars do (controls::tooltip_delay).
pub const TOOLTIP_WARM: Duration = Duration::from_millis(400);
// How far below the pointer's tip a tooltip's box starts, so the arrow
// doesn't cover its first words.
pub const TOOLTIP_DROP: f32 = 20.;
// The widest a tooltip grows before its text wraps.
pub const W_TOOLTIP: f32 = 340.;
// How long work runs before a spinner says so: a search that is done
// sooner never shows one.
pub const BUSY_DELAY: Duration = Duration::from_millis(200);
pub const TOOLTIP_DELAY_STATUS: Duration = Duration::from_millis(200);
// How far a toast starts below its place, how far it sinks on its way out,
// and how far above its place a new sidebar row starts.
pub const RISE_TOAST: f32 = 8.;
pub const DROP_TOAST: f32 = 4.;
// Toasts pile up as a stack, the newest in front: each older one behind it
// peeks PEEK_TOAST px above the one in front, INSET_TOAST px narrower on
// each side and DIM_TOAST of the way to the sidebar's color per step back
// (opaque all the same), PEEKS_TOAST of them at
// most; any older ones wait out of sight until the pointer fans the stack
// out, when every toast stands in its own place, S8 apart.
pub const PEEK_TOAST: f32 = 8.;
pub const INSET_TOAST: f32 = 6.;
pub const DIM_TOAST: f32 = 0.18;
pub const PEEKS_TOAST: usize = 3;
// A toast swiped toward the window's edge follows the pointer and goes once
// it is SWIPE_TOAST px out, or flung faster than FLICK_TOAST px a second;
// the other way it gives no more than PULL_TOAST px, harder the further it
// goes. A press has to move SLOP_TOAST px before it is a swipe, so a click
// on the text or a button stays a click.
pub const SWIPE_TOAST: f32 = 72.;
pub const FLICK_TOAST: f32 = 500.;
pub const PULL_TOAST: f32 = 24.;
pub const SLOP_TOAST: f32 = 4.;
pub const EASE_IN: f32 = 6.;
// Switching workspaces: the sidebar's list and the panes of the one coming
// in start this far to its side, toward where it sits in the strip, and
// this visible, and glide into place.
pub const SLIDE_SPACE: f32 = 56.;
pub const SLIDE_SPACE_FROM: f32 = 0.15;
// The halo when a tab starts waiting on you: PULSES beats of PULSE each.
pub const PULSE: Duration = Duration::from_millis(700);
pub const PULSES: u32 = 2;
// The ring on a row you jumped to, fading once.
pub const LOCATE: Duration = Duration::from_millis(900);
// A program that has printed nothing this long after it opened is taken
// to start in silence (a REPL with no banner, a script reading its input):
// its pane uncovers and its mark stops spinning. claude and codex can take
// longer to draw from cold, so they get more.
pub const STARTING_GRACE: Duration = Duration::from_secs(3);
pub const AGENT_STARTING_GRACE: Duration = Duration::from_secs(10);
// The spinner turns a twelfth every step.
pub const SPIN_STEP: Duration = Duration::from_millis(75);

// The type roles. Weight and size carry hierarchy before color does, and the
// color is left to the caller. Names and row titles are 14 px, what sits
// under or beside them 12 to 13 px, section headings 13 px medium, card
// titles 16 px semibold, dialog titles 17 over 14 px text and the rare headline 24 px, in the system's own
// font (theme::ui_font), so the window reads at arm's length on a laptop. Mono is for machine text only
// (paths, branches, ids, commands): ages, counts and sizes are sans digits
// of one width (Caption).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Type {
    // The welcome line and the settings title: the rare headline.
    Display,
    // Card titles and sheet headers.
    Title,
    // A dialog's own title, a step over a card's: what the dialog asks or
    // makes, read before anything else in it.
    Dialog,
    // Section headings.
    Heading,
    // Names, menu items, labels, dialog text.
    Body,
    // The active row, a name that wants weight.
    BodyStrong,
    // Button, segment and chip labels.
    Control,
    // Hints, tooltips, footers: one line.
    Small,
    // Text that wraps (a setting's description, a toast's second sentence):
    // Small's size with room between lines.
    Prose,
    // What a dialog says under its title, and an empty state's line: Body's
    // size with room between lines, as it is read rather than scanned.
    Reading,
    // What you type in a palette's search row.
    Search,
    // Section labels, never uppercase; keycaps and badges.
    Label,
    // Ages, counts, memory, sizes: digits that keep one width as they change.
    Caption,
    // Paths, branches, ids, commands.
    Mono,
    // The same, smaller, beside Caption.
    MonoSmall,
    // The word kennel in the sidebar's header, in the brand's face.
    Wordmark,
}

impl Type {
    // Size, line height and weight.
    pub fn metrics(self) -> (f32, f32, FontWeight) {
        match self {
            Type::Display => (24., 30., FontWeight::SEMIBOLD),
            Type::Title => (16., 22., FontWeight::SEMIBOLD),
            Type::Dialog => (17., 24., FontWeight::SEMIBOLD),
            Type::Heading => (13., 18., FontWeight::MEDIUM),
            Type::Body => (14., 20., FontWeight::NORMAL),
            Type::BodyStrong => (14., 20., FontWeight::MEDIUM),
            Type::Control => (13., 18., FontWeight::MEDIUM),
            Type::Small => (13., 18., FontWeight::NORMAL),
            Type::Prose => (13., 20., FontWeight::NORMAL),
            Type::Reading => (14., 21., FontWeight::NORMAL),
            Type::Search => (15., 20., FontWeight::NORMAL),
            Type::Label => (12., 16., FontWeight::MEDIUM),
            Type::Caption => (12., 16., FontWeight::NORMAL),
            Type::Mono => (12.5, 18., FontWeight::NORMAL),
            Type::MonoSmall => (12., 16., FontWeight::MEDIUM),
            Type::Wordmark => (15., 20., FontWeight::MEDIUM),
        }
    }

    pub fn mono(self) -> bool {
        matches!(self, Type::Mono | Type::MonoSmall)
    }

    // Digits all one width, so a count or an age that changes doesn't make
    // what follows it shift.
    pub fn tabular(self) -> bool {
        matches!(self, Type::Caption)
    }
}

// The UI's sans family, picked once at startup (theme::init).
static SANS: OnceLock<SharedString> = OnceLock::new();

pub fn set_sans(family: SharedString) {
    let _ = SANS.set(family);
}

// That family, for text shaped by hand outside an element's style, like
// the terminal's scroll badge. None before theme::init, where gpui's own
// default stands in.
pub fn sans() -> Option<SharedString> {
    SANS.get().cloned()
}

pub trait TypeExt: Styled + Sized {
    // Family, size, line height and weight for a role; not color.
    fn typ(self, role: Type) -> Self {
        let (size, line, weight) = role.metrics();
        let family = if role.mono() {
            Some(mono())
        } else if role == Type::Wordmark {
            Some(crate::assets::WORDMARK_FAMILY.into())
        } else {
            SANS.get().cloned()
        };
        let mut el = self
            .text_size(px(size))
            .line_height(px(line))
            .font_weight(weight);
        if role.tabular() {
            el = el.tabular_nums();
        }
        match family {
            Some(family) => el.font_family(family),
            None => el,
        }
    }

    // Digits of one width in whatever role the text has, for a count set
    // among words ("3 of 5 tabs awake"), where Caption's smaller size would
    // stand out.
    fn tabular_nums(self) -> Self {
        self.font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
    }
}

impl<E: Styled> TypeExt for E {}

// The scripts drawn about twice as wide: Hangul Jamo, CJK and kana with
// their punctuation, Hangul syllables, the fullwidth forms, emoji, and the
// rarer CJK ideographs. Punctuation common in tab names, like "…", "—",
// curly quotes and arrows, sits between them and draws narrow.
const WIDE: [(char, char); 9] = [
    ('\u{1100}', '\u{115F}'),
    ('\u{2E80}', '\u{A4CF}'),
    ('\u{AC00}', '\u{D7A3}'),
    ('\u{F900}', '\u{FAFF}'),
    ('\u{FE30}', '\u{FE4F}'),
    ('\u{FF00}', '\u{FF60}'),
    ('\u{FFE0}', '\u{FFE6}'),
    ('\u{1F000}', '\u{1FAFF}'),
    ('\u{20000}', '\u{3FFFD}'),
];

// About how many average characters wide a character is drawn.
pub fn advance(c: char) -> usize {
    if WIDE.iter().any(|(from, to)| (*from..=*to).contains(&c)) {
        2
    } else {
        1
    }
}

// About how wide `text` is drawn, in design px, before layout, from the
// average advance `avg` of its font: a CJK name is twice as wide as its
// count of characters says.
pub fn text_width(text: &str, avg: f32) -> f32 {
    avg * text.chars().map(advance).sum::<usize>() as f32
}

// About how wide `text` is drawn in the sans at 12 px (Label, Caption),
// before layout. Capitals and figures are wider than the average a name of
// lowercase letters gives, so each kind of character counts at its own
// width, and a badge or count sized with it is not cut short.
pub fn small_width(text: &str) -> f32 {
    use super::theme::{CAPS_LABEL, FIGURE_LABEL, UI_LABEL, WIDEST_LABEL};
    text.chars()
        .map(|c| match c {
            // CJK and emoji are about a square.
            c if advance(c) > 1 => WIDEST_LABEL,
            'M' | 'W' | 'm' | 'w' | '%' => WIDEST_LABEL,
            c if c.is_ascii_digit() || c == '+' || c == '~' => FIGURE_LABEL,
            c if c.is_uppercase() => CAPS_LABEL,
            _ => UI_LABEL,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::{FontWeight, Type, small_width, stroke_at, text_width};

    #[test]
    fn wide_scripts_and_emoji_count_twice_in_an_estimated_width() {
        assert_eq!(text_width("api", 7.), 21.);
        // A 12 character CJK name draws about 156 px at 13 px, not 84.
        assert_eq!(text_width("日本語のタブ名前です日本", 7.), 168.);
        assert_eq!(text_width("한국", 7.), 28.);
        assert_eq!(text_width("ship 🚀", 7.), 49.);
        assert_eq!(text_width("ＡＢ", 7.), 28.);
        // Punctuation and arrows above Latin are narrow.
        assert_eq!(text_width("a…b—c “d” →", 7.), 77.);
    }

    #[test]
    fn capitals_and_figures_count_wider_at_12_px() {
        // What SF Pro Medium draws at 12 px: "Folder gone" 69.7, "99+"
        // 23.5 and "~42%" 35.1.
        assert!(small_width("Folder gone") >= 69.7);
        assert!(small_width("99+") >= 23.5);
        assert!(small_width("~42%") >= 35.1);
        assert!(small_width("WORK") >= 37.3);
        assert!(small_width("412 MB") >= 45.6);
        assert!(small_width("1h 20m") >= 44.9);
        assert!(small_width("MMMM") > small_width("mono"));
        assert!(small_width("WORK") > small_width("work"));
        assert_eq!(small_width("日本"), small_width("MW"));
    }

    #[test]
    fn a_stroke_is_a_whole_number_of_device_pixels() {
        // 1.5 at 1x rounds to 2, at 2x it is 3 device pixels, and at 125%
        // it is 2 device pixels: 1.6 logical.
        assert_eq!(stroke_at(1.5, 1., 1.), 2.);
        assert_eq!(stroke_at(1.5, 1., 2.), 1.5);
        assert!((stroke_at(1.5, 1., 1.25) - 1.6).abs() < 1e-6);
        // Never thinner than one device pixel, even at the smallest size.
        assert_eq!(stroke_at(0.2, 0.8, 1.), 1.);
        assert_eq!(stroke_at(0.2, 0.8, 2.), 0.5);
        // The interface size scales it before it is rounded.
        assert_eq!(stroke_at(1.5, 1.5, 1.), 2.);
        assert_eq!(stroke_at(1.5, 1.5, 2.), 2.5);
        for device in [1., 1.25, 1.5, 1.75, 2., 3.] {
            for scale in [0.8, 0.9, 1., 1.1, 1.25, 1.5] {
                let px = stroke_at(1.5, scale, device) * device;
                assert!((px - px.round()).abs() < 1e-4, "{scale} at {device}");
            }
        }
    }

    // A file that sizes things with px and forgets style's would stay the
    // same size while everything around it scales, so each one says which
    // px it means. The window's own size in the platform modules and main
    // is gpui's on purpose.
    #[test]
    fn views_size_things_at_the_interface_size() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for dir in ["ui", "terminal"] {
            for entry in std::fs::read_dir(src.join(dir)).unwrap() {
                let path = entry.unwrap().path();
                let text = std::fs::read_to_string(&path).unwrap();
                let name = path.file_name().unwrap().to_string_lossy();
                // px( as a call of its own, not set_cell_px( or .px(.
                let calls_px = text.match_indices("px(").any(|(at, _)| {
                    let before = text[..at].chars().next_back();
                    !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
                });
                if name == "style.rs" || !calls_px {
                    continue;
                }
                assert!(text.contains("style::px;"), "{name} sizes with gpui's px");
            }
        }
    }

    #[test]
    fn nothing_is_set_below_twelve_px() {
        let all = [
            Type::Display,
            Type::Title,
            Type::Dialog,
            Type::Heading,
            Type::Body,
            Type::BodyStrong,
            Type::Control,
            Type::Small,
            Type::Prose,
            Type::Reading,
            Type::Search,
            Type::Label,
            Type::Caption,
            Type::Mono,
            Type::MonoSmall,
            Type::Wordmark,
        ];
        for role in all {
            let (size, line, weight) = role.metrics();
            assert!(size >= 12. && line > size, "{role:?}");
            assert!(weight.0 >= FontWeight::NORMAL.0 && weight.0 <= FontWeight::BOLD.0);
        }
    }
}
