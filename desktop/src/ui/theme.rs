use std::sync::OnceLock;

use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;
use kennel::term::{Colors, Rgb};

use super::color::{
    best_on, black, chroma, contrast, ensure, from_oklab, hex, hue_dist, lightness, mix, oklab,
    over, white,
};
use super::palettes::{self, PALETTES, Palette};
use super::style::px;
use crate::assets::Installed;
use crate::platform::ScrollBars;
use crate::prefs::{AccentChoice, Prefs, THEME_DARK, THEME_LIGHT, ThemeChoice};

// The color roles from the design spec. Views use these and nothing else;
// gpui-component's own widgets get the same values through apply(). Every one
// is derived from a palette (see derive), so any theme looks designed.
#[derive(Clone)]
pub struct Tokens {
    // The palette these came from, so views that cache colors (the terminal)
    // can tell when the theme changed.
    pub id: &'static str,
    pub dark: bool,
    pub bg_chrome: Hsla,
    pub bg_pane: Hsla,
    // The old plane of everything that floats, until every caller names
    // raised, field or overlay.
    pub bg_elevated: Hsla,
    // A recessed well, sunk below its surface by its fill alone: quoted
    // text in a question, a card's last lines, quick look's picture.
    pub bg_inset: Hsla,
    // The planes above the pane, each a step more of the text color in the
    // dark (5, 6, 8 and 20%, or more where that wouldn't show: see Step)
    // and near white in the light: cards and
    // secondary buttons, input fields, menus with dialogs and tooltips, and
    // the lifted knob of a segment or a chosen row.
    pub raised: Hsla,
    pub field: Hsla,
    pub overlay: Hsla,
    pub knob: Hsla,
    // The recessed groove a knob sits in: a segmented control, a ghost
    // button's hover.
    pub track: Hsla,
    // The one-pixel rim of a chosen segment's knob. In the light a knob is
    // the pane's own white on a groove barely darker, so the rim is at
    // least the strong border; in the dark the edge. Either takes more of
    // the text color where it would melt into the groove (nord).
    pub knob_edge: Hsla,
    // The one-pixel ring of light round anything raised or floating, drawn
    // as a shadow (see shadow), so floating surfaces need no CSS border.
    pub edge: Hsla,
    // The island takes the rim outside it as its edge: a pane as black as
    // the chrome round it has no plane of its own to show it.
    pub outside_rim: bool,
    // How much darker than drawn the drops of every shadow are: more than 1
    // in a pale light theme, whose cards can't stand off by their fill.
    pub shadow_gain: f32,
    // Under a dialog, a palette, the sidebar floating over a narrow window
    // and quick look.
    pub bg_scrim: Hsla,
    // Hairlines inside a surface and between regions.
    pub divider: Hsla,
    // The old name for divider, until every view uses that.
    pub border_subtle: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    // The edge of a window kennel frames itself (GNOME): floating surfaces
    // inside the window use edge instead.
    pub border_float: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_placeholder: Hsla,
    pub text_disabled: Hsla,
    // Fills, bars and rings.
    pub accent: Hsla,
    // The accent used as text, readable on the pane and on popovers.
    pub accent_text: Hsla,
    pub accent_hover: Hsla,
    pub accent_pressed: Hsla,
    pub accent_fg: Hsla,
    pub accent_soft: Hsla,
    pub focus_ring: Hsla,
    // The status color of a tab whose agent is working: the accent, unless
    // it would read as waiting or as an error.
    pub working: Hsla,
    // "You are here": the keyboard's pick and the ring on a row you jumped
    // to. The accent, unless the accent is
    // the waiting color (kennel's porchlight), which is kept for waiting.
    pub marker: Hsla,
    // The dot on a tab whose finished turn you haven't seen: the palette's
    // blue, kept apart from waiting, errors and working.
    pub done: Hsla,
    pub ok: Hsla,
    pub ok_text: Hsla,
    pub ok_soft: Hsla,
    pub warn: Hsla,
    pub warn_text: Hsla,
    pub warn_soft: Hsla,
    // The warm wash on a mini row that waits on you, kept below hover.
    pub warn_wash: Hsla,
    // The text of the waiting timer's pill (warn_soft) on a sidebar row:
    // warn_text, pushed further where the row's own fills under the pill
    // would leave it short.
    pub warn_pill_text: Hsla,
    pub danger: Hsla,
    pub danger_text: Hsla,
    pub danger_soft: Hsla,
    // A danger button under the pointer: the soft fill a step deeper, never
    // solid, so pointing at it doesn't look like it already acted.
    pub danger_hover: Hsla,
    pub danger_fg: Hsla,
    // A sleeping tab's name and second line, dimmed by color, never opacity.
    pub asleep_text: Hsla,
    pub asleep_muted: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    // The faint face of a window button kennel draws, even at rest, as the
    // desktop's own are on GNOME, and of a neutral badge; hover and press
    // lie over it.
    pub fill_rest: Hsla,
    pub selected: Hsla,
    // The selected fill while its list has the keys in the front window:
    // selected with a little of the accent laid over it.
    pub selected_focused: Hsla,
    pub selected_hover: Hsla,
    // Sidebar rows picked to act on together: a faint tint with an edge,
    // so they never read as the open tab's fill. Both are the marker's, so
    // where the accent is the waiting color (kennel's porchlight) a pick is
    // neutral: orange is for the tab waiting on you.
    pub picked: Hsla,
    pub picked_edge: Hsla,
    // The accent's soft fill under the pointer: a lit chip or toggle.
    pub picked_hover: Hsla,
    pub selection_ui: Hsla,
    pub scrollbar_thumb: Hsla,
    pub scrollbar_thumb_hover: Hsla,
    // An off switch's track, under the pointer, and its edge.
    pub switch_off: Hsla,
    pub switch_off_hover: Hsla,
    pub switch_off_edge: Hsla,
    // A switch's knob: white in every theme, as the systems' are, the
    // raised shadow (Elevation::Raised) setting it off a pale accent.
    pub switch_knob: Hsla,
    // The edge around a theme's preview in settings: faint white or black,
    // not the theme's own, so a theme as light or as dark as the sheet
    // still has one.
    pub preview_edge: Hsla,
    // Black in dark themes, the theme's own ink in light ones.
    pub shadow: Hsla,
    pub terminal: TerminalColors,
}

#[derive(Clone)]
pub struct TerminalColors {
    pub background: Hsla,
    pub foreground: Hsla,
    pub cursor: Hsla,
    pub cursor_text: Hsla,
    pub selection_bg: Hsla,
    pub selection_fg: Hsla,
    pub ansi: [Hsla; 16],
    // Find matches, and the current one with its text.
    pub find_match: Hsla,
    pub find_current: Hsla,
    pub find_current_fg: Hsla,
    // The same foreground and background as bytes, for answering the
    // programs' color queries (codex tints its input box with them).
    pub query: Colors,
}

impl Global for Tokens {}

// Paths, branches, ids and commands are machine text, so they are set in
// mono; the contrast with the sans names separates them without a fourth
// color. Ages, counts and keys are sans (Type::Caption, Type::Label). The family is
// the grid's, picked at start (assets::load_fonts) before any of it is drawn
// and changed with it in the settings.
pub fn mono() -> SharedString {
    crate::terminal::family()
}

// Average advances, close enough to size text before layout: JetBrains Mono
// at Mono's 12.5 px and MonoSmall's 12 px, and the sans at Body's 14 px.
pub const MONO_AVG: f32 = 7.5;
pub const MONO_SMALL_AVG: f32 = 7.2;
pub const UI_AVG: f32 = 7.6;

// The sans at 12 px (Label, Caption), measured in SF Pro Medium, the widest
// of the three systems' fonts: lowercase on average, a capital on average,
// the widest letters (M, W, m, w) and a tabular figure. Text that has to fit
// whole is sized with them by style::small_width, so a name of capitals or
// figures is not cut late.
pub const UI_LABEL: f32 = 6.7;
pub const CAPS_LABEL: f32 = 8.5;
pub const WIDEST_LABEL: f32 = 12.;
pub const FIGURE_LABEL: f32 = 7.9;

// How far a surface sits above the pane: cards and secondary buttons, then
// menus, popovers and tooltips, then dialogs and the palettes. Inset is the
// other way: a knob lifted out of the track it sits in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Elevation {
    Raised,
    Inset,
    Popover,
    Modal,
}

impl Tokens {
    // The window's one-pixel edge where the system draws it (Windows 11, by
    // DWM), which takes no alpha: the strong border laid over the sidebar's
    // color, so it reads as the theme's edge on any wallpaper.
    pub fn window_edge(&self) -> Hsla {
        self.bg_chrome.blend(self.border_strong)
    }

    // The shadow's color at its darkest round a window kennel frames itself
    // (GNOME on Wayland). Short and even, since it falls in a 10 px margin
    // (platform/client_frame.rs spreads it); a little lighter in light
    // themes, as every shadow here is.
    pub fn window_shadow(&self) -> Hsla {
        self.shadow.opacity(if self.dark { 0.32 } else { 0.24 })
    }

    // Every stack starts with the edge: a one-pixel ring of the text color
    // with no blur, so the surface's outline is light rather than a line and
    // takes no room from its padding. In the dark it sits inside, where it
    // reads as the light catching the rim, with a dark ring just outside; in
    // the light it sits outside. Then two small drops, the widest pulled in
    // by a negative spread so it falls below the surface, not round it.
    // Never more than four layers: wide stacked blurs band in GPUI.
    pub fn shadow(&self, level: Elevation) -> Vec<BoxShadow> {
        let ink = |y: f32, blur: f32, spread: f32, alpha: f32| {
            shadow(
                self.shadow.opacity(alpha * self.shadow_gain),
                y,
                blur,
                spread,
            )
        };
        let inset = |s: BoxShadow| BoxShadow { inset: true, ..s };
        // What floats (a dialog, a palette, a menu, a popover) takes the
        // float border's stronger ring: over a black terminal no drop shows,
        // and the ring alone has to say it is a layer.
        let edge = match level {
            Elevation::Modal | Elevation::Popover => shadow(self.border_float, 0., 0., 1.),
            _ => shadow(self.edge, 0., 0., 1.),
        };
        if self.dark {
            let rim = inset(edge);
            match level {
                Elevation::Raised => vec![
                    rim,
                    ink(0., 0., 1., 0.22),
                    ink(1., 2., 0., 0.20),
                    ink(2., 4., 0., 0.12),
                ],
                // A shade along the knob's foot lifts it off the track.
                Elevation::Inset => vec![rim, inset(ink(-1., 0., 0., 0.25))],
                // The one frame of menus, popovers and palettes, with a line
                // of light along its top edge inside, as a lit sheet's lip
                // catches it: no blur, so it costs nothing and never bands.
                Elevation::Popover => vec![
                    rim,
                    inset(shadow(self.text_primary.opacity(TOP_LIGHT), 1., 0., 0.)),
                    ink(0., 0., 1., 0.36),
                    ink(2., 6., 0., 0.24),
                    ink(10., 28., -4., 0.40),
                ],
                Elevation::Modal => vec![
                    rim,
                    ink(0., 0., 1., 0.32),
                    ink(4., 12., 0., 0.24),
                    ink(24., 56., -8., 0.48),
                ],
            }
        } else {
            match level {
                Elevation::Raised => vec![edge, ink(1., 2., -1., 0.06), ink(2., 4., 0., 0.03)],
                Elevation::Inset => vec![inset(edge), inset(ink(-1., 0., 0., 0.05))],
                Elevation::Popover => vec![
                    edge,
                    ink(2., 4., 0., 0.06),
                    ink(8., 20., -4., 0.12),
                    ink(18., 40., -8., 0.10),
                ],
                // The light scrim is faint, so a dialog's own drops say it
                // floats: deeper than a popover's.
                Elevation::Modal => vec![
                    edge,
                    ink(2., 6., 0., 0.06),
                    ink(12., 24., -6., 0.12),
                    ink(32., 64., -12., 0.20),
                ],
            }
        }
    }

    // Only the layers outside the surface: for a surface whose inside is
    // covered edge to edge (the sidebar floating over the pane) or that
    // draws its own edge (a file chip). Where the island would melt into
    // the chrome (outside_rim), the dark rim moves outside instead of going,
    // since no drop shows on black.
    pub fn outer_shadow(&self, level: Elevation) -> Vec<BoxShadow> {
        let mut layers = self.shadow(level);
        if self.outside_rim {
            // The dark ring just outside would lie over it.
            layers[0].inset = false;
            let rim = layers[0].color;
            layers.retain(|s| s.color == rim || s.blur_radius > px(0.));
        }
        layers.retain(|s| !s.inset);
        layers
    }
}

fn shadow(color: Hsla, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

// The accent of your own, kept apart from the tokens so a preview of another
// theme still wears it.
struct Accent(Option<AccentChoice>);

impl Global for Accent {}

pub fn init(prefs: &Prefs, installed: &mut Installed, cx: &mut App) {
    let appearance = cx.window_appearance();
    apply(prefs, appearance, cx);
    let family = ui_font(installed.get(), cx);
    super::style::set_sans(family.clone());
    Theme::global_mut(cx).font_family = family;
}

// The system's own interface font, as native apps on it use
// (platform::fonts::ui_families): gpui's name for it is taken as it is, and
// a named family only while it is installed with a medium face of its own.
// GPUI draws one face per weight and cannot vary a variable font, so a
// family whose medium resolves to its regular face (Adwaita Sans ships one
// variable file) would lose the labels' and the unseen tabs' weight; the
// first family installed at all is the fallback, then gpui's default.
fn ui_font(installed: &[String], cx: &App) -> SharedString {
    let families = crate::platform::fonts::ui_families();
    let has_weights = |family: &str| {
        let regular = cx.text_system().resolve_font(&font(family.to_string()));
        let medium = cx.text_system().resolve_font(&Font {
            weight: FontWeight::MEDIUM,
            ..font(family.to_string())
        });
        regular != medium
    };
    let is_installed = |family: &str| installed.iter().any(|name| name == family);
    families
        .iter()
        .find(|family| {
            **family == crate::platform::SYSTEM_UI || (is_installed(family) && has_weights(family))
        })
        .or_else(|| families.iter().find(|family| is_installed(family)))
        .map_or(crate::platform::SYSTEM_UI, |family| *family)
        .into()
}

// The palette the settings pick for this desktop: the mode decides dark or
// light (system follows the desktop), then that side's theme. A theme id this
// version doesn't have means kennel's own.
pub fn resolve(prefs: &Prefs, appearance: WindowAppearance) -> &'static Palette {
    let dark = match prefs.theme {
        ThemeChoice::System => matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
        ThemeChoice::Dark => true,
        ThemeChoice::Light => false,
    };
    let (id, fallback) = if dark {
        (&prefs.theme_dark, THEME_DARK)
    } else {
        (&prefs.theme_light, THEME_LIGHT)
    };
    palettes::by_id(id)
        .or_else(|| palettes::by_id(fallback))
        .unwrap_or(&PALETTES[0])
}

// Called at startup, when the desktop switches between light and dark, and
// when a setting changes. The caller refreshes the windows.
pub fn apply(prefs: &Prefs, appearance: WindowAppearance, cx: &mut App) {
    cx.set_global(Accent(prefs.accent));
    set(resolve(prefs, appearance), prefs.accent, cx);
}

// Shows a theme without saving it, keeping your accent: the gallery's arrow
// keys and the theme= demo step. apply puts the saved one back.
pub fn preview(id: &str, cx: &mut App) {
    let Some(palette) = palettes::by_id(id) else {
        return;
    };
    let accent = cx.try_global::<Accent>().and_then(|a| a.0);
    set(palette, accent, cx);
}

fn set(palette: &'static Palette, accent: Option<AccentChoice>, cx: &mut App) {
    let tokens = match accent {
        None => derived(palette.id).clone(),
        Some(_) => derive(palette, accent),
    };
    push(&tokens, cx);
    cx.set_global(tokens);
}

// A theme's tokens with its own accent, derived the first time they are
// asked for and kept, so a gallery of every theme costs nothing per frame.
// An unknown id gets kennel's own.
pub fn derived(id: &str) -> &'static Tokens {
    static DERIVED: [OnceLock<Tokens>; PALETTES.len()] =
        [const { OnceLock::new() }; PALETTES.len()];
    let index = PALETTES.iter().position(|p| p.id == id).unwrap_or(0);
    DERIVED[index].get_or_init(|| derive(&PALETTES[index], None))
}

pub fn tokens(cx: &App) -> &Tokens {
    cx.global::<Tokens>()
}

// Hands the values to gpui-component, whose inputs and scrollbars kennel uses.
fn push(t: &Tokens, cx: &mut App) {
    let mode = if t.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    let scrollbars = scrollbar_mode(crate::platform::window::scroll_bars(cx));
    Theme::update(cx, |theme| {
        theme.scrollbar_mode = scrollbars;
        theme.background = t.bg_pane;
        theme.sidebar = t.bg_chrome;
        theme.sidebar_border = t.divider;
        theme.popover = t.overlay;
        theme.popover_foreground = t.text_primary;
        theme.border = t.border;
        theme.input = t.border_strong;
        theme.window_border = t.border;
        theme.foreground = t.text_primary;
        // kennel draws its own muted text; gpui-component's inputs use this
        // color only for their placeholders.
        theme.muted_foreground = t.text_placeholder;
        theme.primary = t.accent;
        theme.primary_hover = t.accent_hover;
        theme.primary_active = t.accent_pressed;
        theme.primary_foreground = t.accent_fg;
        theme.link = t.accent_text;
        theme.ring = t.focus_ring;
        theme.list_hover = t.hover;
        theme.list_active = t.selected;
        theme.list_active_border = t.accent;
        theme.selection = t.selection_ui;
        theme.success = t.ok;
        theme.warning = t.warn;
        theme.danger = t.danger;
        theme.danger_foreground = t.danger_fg;
        theme.overlay = t.bg_scrim;
        theme.caret = t.text_primary;
        theme.scrollbar = transparent_black();
        theme.scrollbar_thumb = t.scrollbar_thumb;
        theme.scrollbar_thumb_hover = t.scrollbar_thumb_hover;
        theme.mono_font_family = mono();
    });
    push_sizes(cx);
}

// Scroll bars as the system's own lists have them.
fn scrollbar_mode(bars: ScrollBars) -> ScrollbarMode {
    match bars {
        ScrollBars::Always => ScrollbarMode::Always,
        ScrollBars::Scrolling => ScrollbarMode::Scrolling,
        ScrollBars::Hover => ScrollbarMode::Hover,
    }
}

// The system's scroll bar setting again, as the window comes back to the
// front, since nothing says when it changes. Only a change refreshes.
pub fn sync_scrollbars(cx: &mut App) {
    let mode = scrollbar_mode(crate::platform::window::scroll_bars(cx));
    if Theme::global(cx).scrollbar_mode != mode {
        Theme::set_scrollbar_mode(mode, cx);
    }
}

// Whether scroll bars stay up, for the terminal's own.
pub fn scrollbars_always(cx: &App) -> bool {
    cx.try_global::<Theme>()
        .is_some_and(|theme| theme.scrollbar_mode == ScrollbarMode::Always)
}

// gpui-component's monospace family: again whenever the terminal's font
// changes.
pub fn push_mono(cx: &mut App) {
    Theme::update(cx, |theme| theme.mono_font_family = mono());
}

// gpui-component's sizes, at the interface size: again whenever it changes.
pub fn push_sizes(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.radius = px(6.);
        theme.radius_lg = px(12.);
        // Body's 12, the interface's size, for gpui-component's own text.
        theme.font_size = px(super::style::Type::Body.metrics().0);
        theme.mono_font_size = px(12.);
    });
}

// One see-through color that paints the same as `top` laid over `under` on
// any surface, so a tinted fill stays a single token that works everywhere.
fn laid_over(top: Hsla, under: Hsla) -> Hsla {
    let (t, u) = (top.to_rgb(), under.to_rgb());
    let a = t.a + u.a * (1. - t.a);
    if a <= 0. {
        return transparent_black();
    }
    let blend = |top: f32, low: f32| (top * t.a + low * u.a * (1. - t.a)) / a;
    Rgba {
        r: blend(t.r, u.r),
        g: blend(t.g, u.g),
        b: blend(t.b, u.b),
        a,
    }
    .into()
}

fn bytes(c: Hsla) -> Rgb {
    let c = c.to_rgb();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    Rgb {
        r: byte(c.r),
        g: byte(c.g),
        b: byte(c.b),
    }
}

// kennel's own themes, for tests.
#[cfg(test)]
pub fn dark() -> Tokens {
    derived(THEME_DARK).clone()
}

#[cfg(test)]
pub fn light() -> Tokens {
    derived(THEME_LIGHT).clone()
}

// How far a plane has to stand off the one under it to read as a layer of
// its own, both as WCAG's contrast ratio, whose flare term weighs a step near
// black as faintly as it shows on a screen, and as lightness as it looks
// (color::lightness). The floors are kennel's own theme's steps, rounded
// down, so every theme reads at least as clearly as it does.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub ratio: f32,
    pub lightness: f32,
}

const fn step(ratio: f32, lightness: f32) -> Step {
    Step { ratio, lightness }
}

// In the dark, over the lighter of the pane and the chrome: cards, fields,
// menus and dialogs; a knob over a menu; a field off a card, a menu off a
// field; and a recessed well below its plane.
pub const RAISED: Step = step(1.085, 0.028);
pub const FIELD: Step = step(1.10, 0.034);
pub const OVERLAY: Step = step(1.14, 0.045);
// The line of light inside a floating surface's top edge in the dark.
pub const TOP_LIGHT: f32 = 0.07;
pub const KNOB: Step = step(1.25, 0.06);
pub const APART: Step = step(1.015, 0.005);
pub const OVER_FIELD: Step = step(1.03, 0.01);
pub const INSET: Step = step(1.05, 0.02);
// Contrast ratios for the fills of the text color laid over a plane, dark
// then light: a hovered row, a chosen one, a segmented control's groove,
// the ring round what is raised and the stronger one round what floats.
// The chosen row in the light is a lift as quiet as the dark's, no more:
// darker, it read as a slab heavier than anything else on the screen.
pub const HOVER: (f32, f32) = (1.12, 1.07);
pub const SELECTED: (f32, f32) = (1.25, 1.15);
// How far the open row may stand off the sidebar in a light theme: enough
// to find it at a glance, never a slab.
pub const OPEN_ROW_LIGHT: std::ops::RangeInclusive<f32> = 1.15..=1.35;
pub const TRACK: (f32, f32) = (1.12, 1.09);
pub const EDGE: (f32, f32) = (1.15, 1.14);
pub const FLOAT_EDGE: (f32, f32) = (1.30, 1.22);
// How far a chosen segment's rim stands off the groove round it, dark then
// light, so which one is chosen shows at a glance.
pub const KNOB_EDGE: (f32, f32) = (1.40, 1.30);
// A light theme whose cards stand less than this off its pane is pale: its
// edge is held to PALE_EDGE and its drops are PALE_SHADOW times as dark.
pub const PALE_FILL: f32 = 1.04;
pub const PALE_EDGE: f32 = 1.20;
const PALE_SHADOW: f32 = 1.4;
// A dark pane less than this off the chrome round it (kennel black) shows
// its island by the rim alone.
pub const ISLAND_STEP: f32 = 1.03;

pub fn stands_off(c: Hsla, under: Hsla, step: Step) -> bool {
    contrast(c, under) >= step.ratio - 1e-3
        && (lightness(c) - lightness(under)).abs() >= step.lightness - 1e-3
}

// Moves a plane's lightness, keeping its hue, away from the planes under it
// (up when `lighter`, down otherwise) until it stands `step` off each.
fn lift(c: Hsla, under: &[Hsla], step: Step, lighter: bool) -> Hsla {
    let [mut l, a, b] = oklab(c);
    let mut out = c;
    for _ in 0..400 {
        if under.iter().all(|&u| stands_off(out, u, step)) {
            break;
        }
        l += if lighter { 0.002 } else { -0.002 };
        if !(0. ..=1.).contains(&l) {
            break;
        }
        out = from_oklab([l, a, b]);
    }
    out
}

// `ink` at `share`, or at as much more of it as it takes, laid over each of
// the planes, to stand `ratio` off every one.
fn share_over(ink: Hsla, share: f32, planes: &[Hsla], ratio: f32) -> Hsla {
    let shows = |a: f32| {
        planes
            .iter()
            .all(|&p| contrast(over(ink.opacity(a), p), p) >= ratio - 1e-3)
    };
    let mut a = share;
    while a < 0.6 && !shows(a) {
        a += 0.005;
    }
    ink.opacity(a)
}

// The least of `ink` from `share` up, laid over each of the planes, that
// stands 3:1 off every one: an edge that is the only sign of a state.
fn indicator(ink: Hsla, share: f32, planes: &[Hsla]) -> Hsla {
    let shows = |a: f32| {
        planes
            .iter()
            .all(|&p| contrast(over(ink.alpha(a), p), p) >= 3. - 1e-3)
    };
    let mut a = share;
    while a < 1. && !shows(a) {
        a += 0.01;
    }
    ink.alpha(a.min(1.))
}

// Every row an asleep tab's name can sit on, flattened: the sidebar's
// plain, open, on screen in another pane or picked, and the switcher's
// plain, highlighted, and under the pointer, which highlights the row it
// is on.
fn asleep_rows(
    chrome: Hsla,
    overlay: Hsla,
    selected: Hsla,
    selected_hover: Hsla,
    hover: Hsla,
    picked: Hsla,
) -> [Hsla; 8] {
    [
        chrome,
        over(selected, chrome),
        over(hover, chrome),
        over(picked, chrome),
        overlay,
        over(selected, overlay),
        over(selected_hover, overlay),
        over(hover, overlay),
    ]
}

// How many times the contrast of the tone under it the primary text keeps
// on each plane, so the tones read apart: an awake name over an asleep
// one, typed text over a field's hint, and a name over its second line.
pub const ASLEEP_STEP: f32 = 1.25;
pub const TONE_STEP: f32 = 1.15;

// Moves `c`'s lightness away from the planes, as ensure does, until on
// each (lower, plane, step) it stands `step` times the lower tone's
// contrast on that plane.
fn outshine(c: Hsla, tones: &[(Hsla, Hsla, f32)], dark: bool) -> Hsla {
    let [mut l, a, b] = oklab(c);
    let mut out = c;
    for _ in 0..200 {
        let apart = tones
            .iter()
            .all(|&(lower, plane, step)| contrast(out, plane) >= step * contrast(lower, plane));
        if apart {
            break;
        }
        l += if dark { 0.005 } else { -0.005 };
        if !(0. ..=1.).contains(&l) {
            break;
        }
        out = from_oklab([l, a, b]);
    }
    out
}

// How many degrees of hue working keeps from waiting where both have one.
pub const WORKING_APART: f32 = 40.;

// Every token from a palette's few colors. Surfaces come from mixing the
// foreground into the background, text and status colors are pushed lighter
// or darker until they read on every surface they sit on, and the rest is
// the foreground or accent at an alpha so it works on any surface. The design
// was checked with a reference script that does the same line for line;
// change the two together.
// Whether the done dot reads as its own state: a color, and not one read
// as waiting, an error or working. A near-white working has no hue to
// clash with.
fn done_apart(done: Hsla, warn: Hsla, danger: Hsla, working: Hsla) -> bool {
    chroma(done) >= 0.04
        && hue_dist(done, warn) >= 30.
        && hue_dist(done, danger) >= 20.
        && (hue_dist(done, working) >= 30. || chroma(working) < 0.04)
}

pub fn derive(p: &Palette, accent: Option<AccentChoice>) -> Tokens {
    let dark = p.dark;
    let (bg, fg) = (hex(p.bg), hex(p.fg));
    let pick = |dk: f32, lt: f32| if dark { dk } else { lt };
    let a = |dk: f32, lt: f32| fg.opacity(pick(dk, lt));

    // The chrome is one quiet step from the pane: too close and it gets one,
    // too far and it is pulled back.
    let pane = bg;
    let alt = hex(p.bg_alt);
    let [bg_l, bg_a, bg_b] = oklab(bg);
    let step = oklab(alt)[0] - bg_l;
    let chrome = if step.abs() < 0.012 {
        from_oklab([bg_l - 0.025, bg_a, bg_b])
    } else if step.abs() > 0.05 {
        mix(bg, alt, 0.05 / step.abs())
    } else {
        alt
    };
    // In the dark each plane above the pane takes a little more of the
    // text color, from whichever of the pane and the sidebar is lighter so a
    // menu over either lifts; in the light they are near white, and a knob
    // is the pane itself, lifted by its shadow.
    let base = if oklab(pane)[0] >= oklab(chrome)[0] {
        pane
    } else {
        chrome
    };
    // A share of the text color is only a starting point: on a black or a
    // dim pane it barely registers, so each plane is lifted further until
    // it stands at least its step (see STEPS) off the planes under it.
    let (raised, field, overlay, knob) = if dark {
        let step = |share: f32| mix(base, fg, share);
        let raised = lift(step(0.05), &[base], RAISED, true);
        let field = lift(
            lift(step(0.06), &[base], FIELD, true),
            &[raised],
            APART,
            true,
        );
        let overlay = lift(
            lift(step(0.08), &[base], OVERLAY, true),
            &[field],
            OVER_FIELD,
            true,
        );
        (
            raised,
            field,
            overlay,
            lift(step(0.20), &[overlay], KNOB, true),
        )
    } else {
        let elevated = mix(bg, white(), 0.7);
        (elevated, elevated, elevated, pane)
    };
    // A recessed well, sunk a step below the plane it sits in.
    let elevated = field;
    let inset = if dark {
        mix(elevated, black(), 0.18)
    } else {
        mix(elevated, fg, 0.04)
    };
    let inset = lift(inset, &[elevated], INSET, false);
    // A pale theme's cards are as white as its pane, or nearly, so their
    // fill can't lift them: the edge and the shadows round them take more
    // of the ink instead.
    let pale = !dark && contrast(raised, pane) < PALE_FILL;
    let surfaces = [chrome, pane, elevated, raised, field, overlay];
    let reading = [pane, elevated, raised, field, overlay];

    // The primary text reads on a knob too: a chosen segment's label; and
    // on a chosen row, lifted out of the sidebar, the pane or a palette
    // (controls::lift), where a pale theme's fill would leave it short.
    // In the light a chosen row needs more of the ink than in the dark to
    // stand out of a pale sidebar as clearly: 12% read as a faint grey pill.
    let rows = [chrome, pane, overlay];
    let selected = share_over(fg, pick(0.11, 0.115), &rows, pick(SELECTED.0, SELECTED.1));
    let selected_hover = fg.opacity(selected.a + 0.04);
    let chosen = [chrome, pane, overlay].map(|plane| over(selected, plane));
    let open_hovered = [chrome, pane, overlay].map(|plane| over(selected_hover, plane));
    let hover = share_over(fg, pick(0.06, 0.05), &rows, pick(HOVER.0, HOVER.1));
    // And on a row under the pointer, open or not, in the sidebar and in
    // a palette, where the pointer highlights the row it is on.
    let text_primary = ensure(
        fg,
        &[
            &surfaces[..],
            &[knob, over(hover, chrome), over(hover, overlay)],
            &chosen[..],
            &open_hovered[..],
        ]
        .concat(),
        4.5,
        dark,
    );
    // The second line of the open row is words too (a path, an age), so
    // it reads at 4.5:1 on the row's fill as well, in the sidebar and the
    // pane. A palette's lit row keeps 3:1 for it: held to more, the theme
    // whose text is already near its floor (nord) lost its second tone.
    let text_secondary = ensure(
        hex(p.fg_muted_aa.unwrap_or(p.fg_muted)),
        &[&surfaces[..], &chosen[..2]].concat(),
        4.5,
        dark,
    );
    // Content speaks in two tones, primary and secondary, and nothing else:
    // a third grey between them only made names, glyphs and counts fade
    // into each other. Muted stays as a name for what sits back (icons at
    // rest, hints, counts) and is the secondary tone; what can't be used
    // is text_disabled.
    let text_muted = text_secondary;
    // A field's hint is text someone has to read ("Jump to a tab"), so it
    // reads at 4.5:1 wherever a field sits. Some fields have only an icon
    // beside them, so what is typed stays a clear step stronger than the
    // hint (TONE_STEP, below), and an empty field doesn't read as filled.
    let text_placeholder = ensure(
        mix(text_secondary, pane, 0.45),
        &[&surfaces[..], &[inset]].concat(),
        4.5,
        dark,
    );

    let own = match accent {
        Some(choice) => p.term.ansi[choice.ansi()],
        None => p.accent,
    };
    // The colors used as words read on the sidebar too, where a row's
    // waiting time and a folder's counts sit, as well as on the planes
    // you read on.
    let worded = [&[chrome][..], &reading[..]].concat();
    let accent = ensure(hex(own), &surfaces, 3., dark);
    let accent_text = ensure(hex(own), &worded, 4.5, dark);
    let accent_fg = match hex(p.accent_fg) {
        given if contrast(given, accent) >= 4.5 => given,
        _ => best_on(accent, &[bg, white(), black()]),
    };

    let status = |rgb: u32| {
        let c = hex(rgb);
        let fill = ensure(c, &surfaces, 3., dark);
        (
            fill,
            ensure(c, &worded, 4.5, dark),
            fill.opacity(pick(0.14, 0.12)),
        )
    };
    let (ok, ok_text, ok_soft) = status(p.ok);
    let (warn, warn_text, warn_soft) = status(p.warn);
    let (danger, danger_text, danger_soft) = status(p.danger);
    // A danger button's label sits on its own soft fill, a step deeper under
    // the pointer, and still reads there, as a closing menu line does lit.
    let danger_hover = danger.opacity(0.20);
    let danger_faces: Vec<Hsla> = [danger_soft, danger_hover]
        .iter()
        .flat_map(|&fill| reading.iter().map(move |&s| over(fill, s)))
        .chain([over(selected, overlay)])
        .collect();
    let danger_text = ensure(danger_text, &danger_faces, 4.5, dark);
    // A waiting mini row's wash is lighter on dark, where the pale warn lifts
    // the row more than it warms it.
    let warn_wash = warn.opacity(pick(0.04, 0.06));
    // Amber means waiting on you and nothing else, so where the accent is
    // the waiting color, "you are here" is the text color, and so is a
    // pick: a faint fill and an edge, a step quieter than the accent's.
    let accent_is_waiting = hue_dist(accent, warn) < 30.;
    let picked_fill = |text: Hsla| {
        if accent_is_waiting {
            text.opacity(0.05)
        } else {
            accent.opacity(pick(0.10, 0.08))
        }
    };
    // An asleep tab still opens, so its name is held to the bar for words
    // on every row it can sit on (asleep_rows). Nothing else marks a row
    // asleep, so an awake name stays ASLEEP_STEP stronger on each: where
    // the text has no room above the bar (ayu light, solarized light), it
    // is the awake name that darkens. Typed text keeps TONE_STEP over a
    // field's hint, and a name over its second line, for the same reason.
    let asleep_on = asleep_rows(
        chrome,
        overlay,
        selected,
        selected_hover,
        hover,
        picked_fill(text_primary),
    );
    let asleep_text = ensure(mix(chrome, fg, 0.55), &asleep_on, 4.5, dark);
    let tones: Vec<(Hsla, Hsla, f32)> = asleep_on
        .iter()
        .map(|&row| (asleep_text, row, ASLEEP_STEP))
        .chain([inset, field, overlay].map(|s| (text_placeholder, s, TONE_STEP)))
        .chain(surfaces.map(|s| (text_secondary, s, TONE_STEP)))
        .chain(chosen[..2].iter().map(|&s| (text_secondary, s, TONE_STEP)))
        .collect();
    let text_primary = outshine(text_primary, &tones, dark);
    let marker = if accent_is_waiting {
        text_primary
    } else {
        accent
    };
    let (picked, picked_edge) = if accent_is_waiting {
        (picked_fill(marker), marker.opacity(pick(0.30, 0.36)))
    } else {
        (picked_fill(marker), accent.opacity(pick(0.45, 0.50)))
    };
    // The edge is the only sign a row is picked, so it reads at 3:1, as
    // any indicator does: against the sidebar outside it and the row's own
    // fill inside, the open row's when the open tab is picked too. It
    // takes no more of its color than that.
    let edged = [chrome, over(picked, chrome), chosen[0]];
    let picked_edge = indicator(
        ensure(picked_edge.alpha(1.), &edged, 3., dark),
        picked_edge.a,
        &edged,
    );
    let picked_hover = accent.opacity(pick(0.15, 0.12));
    // Every fill a waiting row can have under the pill: plain, on screen
    // in another pane (the hover's fill), open and hovered, picked, and a
    // lit chip's hover. A waiting row has no wash of its own.
    let pill_on = [
        chrome,
        over(hover, chrome),
        over(selected_hover, chrome),
        over(picked, chrome),
        over(picked_hover, chrome),
    ]
    .map(|row| over(warn_soft, row));
    let warn_pill_text = ensure(warn_text, &pill_on, 4.5, dark);
    // White or the background on a danger fill, black when neither reads.
    let danger_fg = match best_on(danger, &[white(), bg]) {
        fg if contrast(fg, danger) >= 4.5 => fg,
        _ => best_on(danger, &[white(), bg, black()]),
    };
    // Working and waiting on you must never read as the same thing. A theme
    // may name its own (kennel's lamplight); otherwise the accent, unless it
    // is too close to waiting or to an error.
    let working = if let Some(own) = p.working {
        ensure(hex(own), &surfaces, 3., dark)
    } else if accent_is_waiting
        // A warm accent next to a yellow waiting (gruvbox's orange) is a
        // step too close to tell busy from your move at a glance.
        || hue_dist(accent, warn) < WORKING_APART
        || hue_dist(accent, danger) < 20.
        || chroma(accent) < 0.04
    {
        ensure(hex(p.term.ansi[4]), &surfaces, 3., dark)
    } else {
        accent
    };
    // Finished and unseen is blue, unless blue is what working already
    // wears (a blue accent): then the palette's cyan or magenta, or a bright one.
    let done_on = [&surfaces[..], &chosen[..], &open_hovered[..]].concat();
    let done = [4, 6, 5, 12, 14, 13]
        .map(|i| ensure(hex(p.term.ansi[i]), &done_on, 3., dark))
        .into_iter()
        .find(|&c| done_apart(c, warn, danger, working))
        .unwrap_or_else(|| ensure(hex(p.term.ansi[4]), &done_on, 3., dark));

    // A selection too faint to see takes on the accent, more of it in small
    // steps until it shows.
    let mut selection_bg = hex(p.term.selection_bg);
    if contrast(selection_bg, bg) < 1.5 {
        let mut share = 0.28;
        selection_bg = mix(bg, accent, share);
        while contrast(selection_bg, bg) < 1.5 && share < 0.6 {
            share += 0.04;
            selection_bg = mix(bg, accent, share);
        }
    }
    let selection_fg = match hex(p.term.selection_fg) {
        given if contrast(given, selection_bg) >= 4.5 => given,
        _ => best_on(selection_bg, &[fg, white(), black()]),
    };
    let term_fg = hex(p.term.foreground);
    // The cursor is where your typing goes, so it shows at 3:1 on the
    // terminal, as any indicator does; the letter under it reads on it.
    let cursor = ensure(hex(p.term.cursor), &[bg], 3., dark);
    let cursor_text = match hex(p.term.cursor_text) {
        given if contrast(given, cursor) >= 4.5 => given,
        _ => best_on(cursor, &[bg, term_fg, white(), black()]),
    };
    // The ring round what is raised: in the dark it is drawn inside, so it
    // has to show on the planes it outlines; in the light outside, on the
    // planes under it, more so where the fill can't help (pale). What
    // floats takes the stronger float ring, held to a higher floor.
    // A black theme's pane is as black as the chrome round it, so the
    // island takes the rim outside as its edge (outer_shadow), and the
    // ring has to show on the chrome too.
    let outside_rim = dark && contrast(pane, chrome) < ISLAND_STEP;
    let rimmed: Vec<Hsla> = if dark {
        let mut planes = vec![raised, field, overlay];
        if outside_rim {
            planes.push(chrome);
        }
        planes
    } else {
        vec![chrome, pane]
    };
    let edge_floor = match (dark, pale) {
        (true, _) => EDGE.0,
        (false, false) => EDGE.1,
        (false, true) => PALE_EDGE,
    };
    let edge = share_over(text_primary, pick(0.07, 0.08), &rimmed, edge_floor);
    let float_on = if dark {
        vec![overlay]
    } else {
        vec![chrome, pane]
    };
    let border_float = share_over(
        fg,
        pick(0.14, 0.16),
        &float_on,
        pick(FLOAT_EDGE.0, FLOAT_EDGE.1),
    );

    let track = share_over(
        text_primary,
        pick(0.06, 0.07),
        &[pane, raised],
        pick(TRACK.0, TRACK.1),
    );
    let border_strong = a(0.20, 0.25);
    // In the light the knob starts from the strong border, in the dark
    // from the edge, and takes more of the ink until it stands off the
    // groove on a card and on the pane.
    let wells = [raised, pane].map(|plane| over(track, plane));
    let mut share = if dark { edge.a } else { border_strong.a };
    while wells.iter().any(|&well| {
        contrast(over(text_primary.opacity(share), knob), well)
            < pick(KNOB_EDGE.0, KNOB_EDGE.1) - 1e-3
    }) && share < 0.6
    {
        share += 0.005;
    }
    let knob_edge = text_primary.opacity(share);

    Tokens {
        id: p.id,
        dark,
        bg_chrome: chrome,
        bg_pane: pane,
        bg_elevated: elevated,
        bg_inset: inset,
        raised,
        field,
        overlay,
        knob,
        track,
        knob_edge,
        edge,
        border_float,
        outside_rim,
        shadow_gain: if pale { PALE_SHADOW } else { 1. },
        // One dim under everything modal that floats over the window,
        // deep enough that the terminal's text behind a dialog or a palette
        // reads as set back, even on a black theme where the dim can't
        // darken the background itself, only what is drawn on it. In the
        // light a deep dim turns the window to a muddy grey, so it only
        // sets the window back a step and the dialog's shadow does the rest.
        bg_scrim: if dark {
            black().opacity(0.56)
        } else {
            mix(fg, black(), 0.5).opacity(0.12)
        },
        divider: a(0.08, 0.10),
        border_subtle: a(0.08, 0.10),
        border: a(0.12, 0.15),
        border_strong,
        text_primary,
        text_secondary,
        text_muted,
        text_placeholder,
        text_disabled: mix(fg, elevated, 0.6),
        accent,
        accent_text,
        // A step toward the text color, or toward the background where
        // that would leave the label on it short (an accent that wears
        // light text in a dark theme).
        accent_hover: match mix(accent, text_primary, 0.12) {
            hover if contrast(accent_fg, hover) >= 4.5 => hover,
            _ => mix(accent, bg, 0.12),
        },
        accent_pressed: if dark {
            mix(accent, bg, 0.12)
        } else {
            mix(accent, black(), 0.18)
        },
        accent_fg,
        accent_soft: accent.opacity(pick(0.16, 0.12)),
        // Solid, so the ring that says where the keys are reads at 3:1 on
        // every surface a control sits on, input wells included.
        focus_ring: ensure(
            accent,
            &[chrome, pane, elevated, inset, raised, field, overlay],
            3.,
            dark,
        ),
        working,
        marker,
        done,
        ok,
        ok_text,
        ok_soft,
        warn,
        warn_text,
        warn_soft,
        warn_wash,
        warn_pill_text,
        danger,
        danger_text,
        danger_soft,
        danger_hover,
        danger_fg,
        asleep_text,
        asleep_muted: ensure(mix(chrome, text_muted, 0.6), &[chrome], 2.5, dark),
        hover,
        pressed: fg.opacity(hover.a + pick(0.04, 0.03)),
        fill_rest: text_primary.opacity(0.08),
        selected,
        selected_focused: laid_over(accent.opacity(0.18), selected),
        selected_hover,
        picked,
        picked_edge,
        picked_hover,
        selection_ui: accent.opacity(pick(0.30, 0.22)),
        scrollbar_thumb: a(0.14, 0.18),
        scrollbar_thumb_hover: a(0.24, 0.30),
        switch_off: text_primary.opacity(0.2),
        switch_off_hover: text_primary.opacity(0.28),
        switch_off_edge: text_primary.opacity(0.3),
        switch_knob: white(),
        preview_edge: if dark { white() } else { black() }.opacity(0.1),
        shadow: if dark {
            black()
        } else {
            mix(fg, black(), 0.55)
        },
        terminal: TerminalColors {
            background: bg,
            foreground: term_fg,
            cursor,
            cursor_text,
            selection_bg,
            selection_fg,
            ansi: p.term.ansi.map(hex),
            find_match: warn.opacity(pick(0.30, 0.40)),
            find_current: warn,
            find_current_fg: best_on(warn, &[bg, black(), white()]),
            query: Colors {
                fg: bytes(term_fg),
                bg: bytes(bg),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    // Not super::*: that brings in GPUI's own test attribute.
    use super::super::color::{chroma, contrast, hex, hue_dist, oklab, over};
    use super::{
        AccentChoice, Hsla, PALETTES, Prefs, THEME_DARK, THEME_LIGHT, ThemeChoice,
        WindowAppearance, derive, derived, done_apart, light, palettes, resolve,
    };

    #[test]
    fn scroll_bars_show_when_the_system_says() {
        use crate::platform::ScrollBars;
        use gpui_kit::component::scroll::ScrollbarMode;
        let mode = super::scrollbar_mode;
        assert_eq!(mode(ScrollBars::Always), ScrollbarMode::Always);
        assert_eq!(mode(ScrollBars::Scrolling), ScrollbarMode::Scrolling);
        assert_eq!(mode(ScrollBars::Hover), ScrollbarMode::Hover);
    }

    fn rgb_of(c: Hsla) -> [i32; 3] {
        let c = c.to_rgb();
        [c.r, c.g, c.b].map(|v| (v * 255.).round() as i32)
    }

    fn parse(text: &str) -> [i32; 3] {
        let v = u32::from_str_radix(text.trim_start_matches('#'), 16).unwrap();
        let [_, r, g, b] = v.to_be_bytes();
        [r, g, b].map(i32::from)
    }

    #[test]
    fn every_theme_meets_the_contrast_rules() {
        let accents = [None]
            .into_iter()
            .chain(AccentChoice::ALL.iter().copied().map(Some));
        for (p, accent) in PALETTES
            .iter()
            .flat_map(|p| accents.clone().map(move |a| (p, a)))
        {
            let t = derive(p, accent);
            let id = format!("{} {accent:?}", p.id);
            let check = |what: &str, c: Hsla, surfaces: &[Hsla], min: f32| {
                for &s in surfaces {
                    let ratio = contrast(c, s);
                    assert!(ratio >= min - 1e-3, "{id}: {what} {ratio:.2} < {min}");
                }
            };
            let main = [
                t.bg_chrome,
                t.bg_pane,
                t.bg_elevated,
                t.raised,
                t.field,
                t.overlay,
            ];
            let reading = [t.bg_pane, t.bg_elevated, t.raised, t.field, t.overlay];
            check("text_primary", t.text_primary, &main, 4.5);
            check("text_primary on a knob", t.text_primary, &[t.knob], 4.5);
            check("text_secondary", t.text_secondary, &main, 4.5);
            check("text_muted", t.text_muted, &main, 4.5);
            // A menu line that can't be used fades to half strength, but
            // the note saying why stays muted at full strength on the
            // popover (menu.rs, draw_line), so it reads as muted text does
            // everywhere else.
            check("why a menu line is off", t.text_muted, &[t.overlay], 4.5);
            // A name on a row under the pointer, open or not, in the
            // sidebar and in a palette.
            let pointed = [t.bg_chrome, t.overlay]
                .into_iter()
                .flat_map(|s| [over(t.hover, s), over(t.selected_hover, s)]);
            check(
                "text_primary under the pointer",
                t.text_primary,
                &pointed.collect::<Vec<_>>(),
                4.5,
            );
            // The tones read apart: one stronger than the other where both
            // can sit, by a step you can see.
            let apart = |what: &str, strong: Hsla, weak: Hsla, planes: &[Hsla], step: f32| {
                for &s in planes {
                    let (strong, weak) = (contrast(strong, s), contrast(weak, s));
                    assert!(
                        strong >= step * weak - 1e-2,
                        "{id}: {what} {strong:.2} against {weak:.2}"
                    );
                }
            };
            // A field's hint, wherever a field sits, and still a step
            // under what was typed into it.
            check("text_placeholder", t.text_placeholder, &main, 4.5);
            check("text_placeholder", t.text_placeholder, &[t.bg_inset], 4.5);
            apart(
                "typed text over its hint",
                t.text_primary,
                t.text_placeholder,
                &[t.bg_inset, t.field, t.overlay],
                super::TONE_STEP,
            );
            apart(
                "text_primary over text_secondary",
                t.text_primary,
                t.text_secondary,
                &main,
                super::TONE_STEP,
            );
            for (what, c) in [
                ("accent", t.accent),
                ("ok", t.ok),
                ("warn", t.warn),
                ("danger", t.danger),
                ("working", t.working),
                ("marker", t.marker),
                ("done", t.done),
            ] {
                check(what, c, &main, 3.);
            }
            // The done dot also sits on the open row, hovered or not.
            for (what, fill) in [("open", t.selected), ("hovered open", t.selected_hover)] {
                let rows = [t.bg_chrome, t.bg_pane, t.overlay].map(|plane| over(fill, plane));
                check(&format!("done on the {what} row"), t.done, &rows, 3.);
            }
            for (what, c) in [
                ("accent_text", t.accent_text),
                ("danger_text", t.danger_text),
                ("ok_text", t.ok_text),
                ("warn_text", t.warn_text),
            ] {
                // On the sidebar too: a row's waiting time, a folder's
                // counts.
                check(what, c, &main, 4.5);
            }
            check("accent_fg", t.accent_fg, &[t.accent, t.accent_hover], 4.5);
            // A danger button's label, at rest and under the pointer, on
            // every surface a button sits on.
            for fill in [t.danger_soft, t.danger_hover] {
                let faces: Vec<Hsla> = reading.iter().map(|&s| over(fill, s)).collect();
                check("danger_text on its button", t.danger_text, &faces, 4.5);
            }
            // The knob's shadow does the rest on a pale accent. Checked on
            // each theme's own: on catppuccin's cyan it is 1.49.
            if accent.is_none() {
                check("switch_knob", t.switch_knob, &[t.accent], 1.5);
            }
            check("danger_fg", t.danger_fg, &[t.danger], 4.5);
            let term = &t.terminal;
            check(
                "find_current_fg",
                term.find_current_fg,
                &[term.find_current],
                4.5,
            );
            // An asleep tab's name is words on every row it can sit on: in
            // the sidebar plain, open, hovered or picked, and in the
            // switcher plain, highlighted or under the pointer. Nothing
            // else marks it asleep, so it stays a clear step under an awake
            // one's on each.
            let asleep_on = super::asleep_rows(
                t.bg_chrome,
                t.overlay,
                t.selected,
                t.selected_hover,
                t.hover,
                t.picked,
            );
            check("asleep_text", t.asleep_text, &asleep_on, 4.5);
            apart(
                "an awake name over an asleep one",
                t.text_primary,
                t.asleep_text,
                &asleep_on,
                super::ASLEEP_STEP,
            );
            // The cursor shows on the terminal, and the letter under it
            // reads on it. The sixteen colors are the theme's own.
            check("cursor", term.cursor, &[term.background], 3.);
            check("cursor_text", term.cursor_text, &[term.cursor], 4.5);
            // A window button's face shows on both headers, and its glyph
            // reads on it at rest, hovered and pressed.
            for under in [t.bg_chrome, t.bg_pane] {
                let face = over(t.fill_rest, under);
                let ratio = contrast(face, under);
                assert!(ratio > 1.05, "{id}: window button face {ratio:.2}");
                for (what, fill) in [
                    ("at rest", t.fill_rest),
                    ("hovered", t.fill_rest.blend(t.hover)),
                    ("pressed", t.fill_rest.blend(t.pressed)),
                ] {
                    check(
                        &format!("window button glyph {what}"),
                        t.text_secondary,
                        &[over(fill, under)],
                        3.,
                    );
                }
            }
            check("selection_fg", term.selection_fg, &[term.selection_bg], 4.5);
            check("selection_bg", term.selection_bg, &[term.background], 1.5);
            // The selected row still shows on the chrome, and in a light
            // theme as clearly as in the dark, a quiet lift, never a slab.
            let chosen = contrast(over(t.selected, t.bg_chrome), t.bg_chrome);
            assert!(chosen > 1.1, "{id}");
            assert!(
                t.dark || super::OPEN_ROW_LIGHT.contains(&chosen),
                "{id}: open row {chosen:.3} outside {:?}",
                super::OPEN_ROW_LIGHT
            );
            // A picked row's edge, the only sign it is picked, reads at
            // 3:1 on the chrome outside it, on its own fill inside, and on
            // the open row's fill when the open tab is picked too.
            let open = over(t.selected, t.bg_chrome);
            let picked = over(t.picked, t.bg_chrome);
            // The words of the open row's second line.
            for plane in [t.bg_chrome, t.bg_pane] {
                let row = over(t.selected, plane);
                check(
                    "text_secondary on the open row",
                    t.text_secondary,
                    &[row],
                    4.5,
                );
                check("text_muted on the open row", t.text_muted, &[row], 4.5);
            }
            for (what, under) in [
                ("chrome", t.bg_chrome),
                ("picked row", picked),
                ("open row", open),
            ] {
                let ratio = contrast(over(t.picked_edge, under), under);
                assert!(ratio >= 3. - 1e-3, "{id}: picked_edge on {what} {ratio:.2}");
                // With the window in the background the edge is
                // border_strong (tab_row.rs), and it still shows, as the
                // muted marks of the open row still read.
                let ratio = contrast(over(t.border_strong, under), under);
                assert!(ratio > 1.3, "{id}: background edge on {what} {ratio:.2}");
                let ratio = contrast(t.text_muted, under);
                assert!(ratio >= 3., "{id}: muted marks on {what} {ratio:.2}");
            }
            // Undo's timeline draws its counts straight on a copy's fill on
            // the raised sheet: picked (which doesn't deepen, since clicking
            // it does nothing), under the pointer and pressed. Lit fills
            // take every text color down a step, the primary one too, so
            // the counts are held to 3:1, the bar for secondary text here.
            for (fill, f) in [
                ("selected", t.selected),
                ("hover", t.hover),
                ("pressed", t.pressed),
            ] {
                let under = over(f, t.overlay);
                for (what, c) in [
                    // The picked copy's time.
                    ("text_secondary", t.text_secondary),
                    ("text_muted", t.text_muted),
                    ("ok_text", t.ok_text),
                    ("danger_text", t.danger_text),
                ] {
                    let ratio = contrast(c, under);
                    assert!(ratio >= 3., "{id}: {what} on a {fill} copy {ratio:.2}");
                }
            }
            // The waiting timer's pill reads on every row it can sit on:
            // a plain one, one on screen in another pane (the hover's
            // fill), the open row (hovered, its strongest fill) and a
            // picked one. A waiting row has no wash of its own.
            for (what, under) in [
                ("waiting row", t.bg_chrome),
                ("row in another pane", over(t.hover, t.bg_chrome)),
                ("open row", over(t.selected_hover, t.bg_chrome)),
                ("picked row", over(t.picked, t.bg_chrome)),
                ("lit chip", over(t.picked_hover, t.bg_chrome)),
            ] {
                let ratio = contrast(t.warn_pill_text, over(t.warn_soft, under));
                assert!(ratio >= 4.5, "{id}: waiting pill on {what} {ratio:.2}");
            }
        }
    }

    // The sidebar is one quiet step from the pane in every theme, so the
    // window reads as two regions without a heavy border; only a pane that
    // is already black (kennel black) has no step left and leans on the
    // divider.
    #[test]
    fn the_sidebar_is_one_quiet_step_from_the_pane() {
        for p in PALETTES {
            let t = derive(p, None);
            let step = (oklab(t.bg_chrome)[0] - oklab(t.bg_pane)[0]).abs();
            if rgb_of(t.bg_pane) == [0, 0, 0] {
                continue;
            }
            assert!((0.012..=0.06).contains(&step), "{}: {step:.3}", p.id);
        }
    }

    // Every shadow stack opens with the edge, a one-pixel ring with no blur
    // (inside in the dark, outside in the light), and stays at four layers
    // or fewer, past which GPUI's blurs band; a popover's top light in the
    // dark, which has no blur, comes on top of those.
    #[test]
    fn every_shadow_starts_with_the_edge_ring() {
        use super::Elevation;
        for p in PALETTES {
            let t = derive(p, None);
            for level in [
                Elevation::Raised,
                Elevation::Inset,
                Elevation::Popover,
                Elevation::Modal,
            ] {
                let stack = t.shadow(level);
                let id = p.id;
                let lit = usize::from(t.dark && level == Elevation::Popover);
                assert!(
                    stack.len() <= 4 + lit,
                    "{id} {level:?}: {} layers",
                    stack.len()
                );
                if lit > 0 {
                    let top = &stack[1];
                    assert!(
                        top.inset && top.blur_radius == super::px(0.),
                        "{id}: top light"
                    );
                    assert_eq!(top.offset, super::point(super::px(0.), super::px(1.)));
                }
                let edge = &stack[0];
                assert_eq!(edge.blur_radius, super::px(0.), "{id} {level:?}");
                assert_eq!(edge.spread_radius, super::px(1.), "{id} {level:?}");
                assert_eq!(edge.offset, super::point(super::px(0.), super::px(0.)));
                let ring = match level {
                    Elevation::Modal | Elevation::Popover => t.border_float,
                    _ => t.edge,
                };
                assert!(edge.color == ring, "{id} {level:?}: not the edge color");
                let inside = t.dark || level == Elevation::Inset;
                assert_eq!(edge.inset, inside, "{id} {level:?}");
                // The old white rim is gone: nothing but the edge is light.
                for layer in &stack[1..] {
                    assert!(layer.color != ring, "{id} {level:?}: two edges");
                }
                // The outer layers alone keep everything but the inset ones,
                // and the rim too, moved outside, where it is the island's
                // only edge.
                let outer = t.outer_shadow(level);
                assert!(outer.iter().all(|s| !s.inset));
                if t.outside_rim {
                    assert!(outer[0].color == ring, "{id} {level:?}: no rim outside");
                } else {
                    assert_eq!(outer.len(), stack.iter().filter(|s| !s.inset).count());
                }
            }
        }
    }

    // The planes step up from the pane in the order things float, in the
    // dark by the text color (raised, field, overlay, then the knob), and
    // each one shows on the pane. The edge, the track and the scrims are
    // the fixed shares the design was drawn with.
    #[test]
    fn the_planes_climb_in_the_order_things_float() {
        for p in PALETTES {
            let t = derive(p, None);
            let id = p.id;
            let l = |c: Hsla| oklab(c)[0];
            if t.dark {
                assert!(l(t.raised) < l(t.field), "{id}");
                assert!(l(t.field) < l(t.overlay), "{id}");
                assert!(l(t.overlay) < l(t.knob), "{id}");
                assert!(l(t.overlay) - l(t.bg_pane) > 0.04, "{id}");
            } else {
                assert!(rgb_of(t.raised) == rgb_of(t.overlay), "{id}");
                assert!(rgb_of(t.knob) == rgb_of(t.bg_pane), "{id}");
            }
            // The edge and the track start from the shares the design was
            // drawn with and only ever take more (the_planes_stand_apart).
            let (edge, track, scrim) = if t.dark {
                (0.07, 0.06, 0.56)
            } else {
                (0.08, 0.07, 0.12)
            };
            assert!(t.edge.a >= edge - 1e-4, "{id}: edge {}", t.edge.a);
            assert!(t.track.a >= track - 1e-4, "{id}: track {}", t.track.a);
            assert!((t.bg_scrim.a - scrim).abs() < 1e-4, "{id}: scrim");
            // The edge shows round an overlay on the pane, inside or out.
            let ring = over(t.edge, if t.dark { t.overlay } else { t.bg_pane });
            let under = if t.dark { t.overlay } else { t.bg_pane };
            assert!(contrast(ring, under) > 1.04, "{id}: edge melts");
        }
    }

    // Every plane stands a visible step off the one under it, in every
    // theme: by lightness as it looks and by contrast, the floors kennel's
    // own theme meets. In the dark each plane is lifted until it does; in a
    // light theme a card can't be whiter than a white pane, so a pale one's
    // edge and shadows take over.
    #[test]
    fn the_planes_stand_apart_in_every_theme() {
        use super::{
            APART, EDGE, FIELD, FLOAT_EDGE, HOVER, INSET, KNOB, KNOB_EDGE, OVER_FIELD, OVERLAY,
            PALE_EDGE, PALE_FILL, RAISED, SELECTED, Step, TRACK, stands_off,
        };
        for p in PALETTES {
            let t = derive(p, None);
            let id = p.id;
            let l = super::super::color::lightness;
            let step = |what: &str, c: Hsla, under: Hsla, floor: Step| {
                assert!(
                    stands_off(c, under, floor),
                    "{id}: {what} {:.3}:1, {:.3} lighter, wants {floor:?}",
                    contrast(c, under),
                    l(c) - l(under),
                );
            };
            let fill = |what: &str, ink: Hsla, planes: &[Hsla], floor: f32| {
                for &plane in planes {
                    let ratio = contrast(over(ink, plane), plane);
                    assert!(ratio >= floor - 1e-3, "{id}: {what} {ratio:.3} < {floor}");
                }
            };
            let pick = |(dark, light): (f32, f32)| if t.dark { dark } else { light };
            let base = if l(t.bg_pane) >= l(t.bg_chrome) {
                t.bg_pane
            } else {
                t.bg_chrome
            };
            if t.dark {
                step("raised", t.raised, base, RAISED);
                step("field", t.field, base, FIELD);
                step("field on a card", t.field, t.raised, APART);
                step("overlay", t.overlay, base, OVERLAY);
                step("overlay over a field", t.overlay, t.field, OVER_FIELD);
                step("knob", t.knob, t.overlay, KNOB);
                // The rim, drawn inside, shows on what it outlines, and the
                // lit plane with it stands off the pane under it.
                fill("edge", t.edge, &[t.raised, t.field, t.overlay], EDGE.0);
                for plane in [t.raised, t.overlay] {
                    let rim = over(t.edge, plane);
                    assert!(contrast(rim, base) >= EDGE.0, "{id}: rim on the pane");
                }
                fill("float edge", t.border_float, &[t.overlay], FLOAT_EDGE.0);
            } else {
                let pale = contrast(t.raised, t.bg_pane) < PALE_FILL;
                let floor = if pale { PALE_EDGE } else { EDGE.1 };
                // Outside, on the planes under it, and against the card it
                // goes round.
                fill("edge", t.edge, &[t.bg_chrome, t.bg_pane], floor);
                let ring = over(t.edge, t.bg_pane);
                assert!(contrast(ring, t.raised) >= floor, "{id}: edge on its card");
                fill(
                    "float edge",
                    t.border_float,
                    &[t.bg_chrome, t.bg_pane],
                    FLOAT_EDGE.1,
                );
                assert!(
                    !pale || t.shadow_gain > 1.,
                    "{id}: pale without deeper drops"
                );
                // The light scrim sets the window back a step, no more,
                // and a dialog stands well off what it dims.
                let dimmed = over(t.bg_scrim, t.bg_pane);
                let back = contrast(dimmed, t.bg_pane);
                assert!((1.1..1.4).contains(&back), "{id}: scrim {back:.2}");
                let lifted = contrast(t.overlay, dimmed);
                assert!(lifted >= 1.15, "{id}: dialog on the scrim {lifted:.2}");
            }
            step("well", t.bg_inset, t.bg_elevated, INSET);
            let rows = [t.bg_chrome, t.bg_pane, t.overlay];
            fill("hover", t.hover, &rows, pick(HOVER));
            fill("selected", t.selected, &rows, pick(SELECTED));
            fill("track", t.track, &[t.bg_pane, t.raised], pick(TRACK));
            // A chosen segment shows in its groove: its rim stands off the
            // track, on a card and on the pane.
            for under in [t.raised, t.bg_pane] {
                let well = over(t.track, under);
                let rim = contrast(over(t.knob_edge, t.knob), well);
                let floor = pick(KNOB_EDGE);
                assert!(rim >= floor - 1e-3, "{id}: knob rim {rim:.3} < {floor}");
            }
            // Each state over a row deepens the one before it.
            assert!(t.pressed.a > t.hover.a && t.selected_hover.a > t.selected.a);
            // The island shows on the chrome: by its own plane, or by the
            // rim moved outside when the two are the same black.
            if t.outside_rim {
                let ring = over(t.edge, t.bg_chrome);
                assert!(contrast(ring, t.bg_chrome) >= EDGE.0, "{id}: island");
                let outer = t.outer_shadow(super::Elevation::Raised);
                assert!(!outer[0].inset && outer[0].color == t.edge, "{id}");
            } else {
                assert!(contrast(t.bg_pane, t.bg_chrome) >= 1.03, "{id}: island");
            }
        }
    }

    // The planes of every theme, for looking over by eye:
    // cargo test -p kennel-desktop plane_table -- --ignored --nocapture
    #[test]
    #[ignore]
    fn plane_table() {
        let hex = |c: Hsla| {
            let [r, g, b] = rgb_of(c);
            format!("#{r:02x}{g:02x}{b:02x}")
        };
        for p in PALETTES {
            let t = derive(p, None);
            let row = [
                ("chrome", t.bg_chrome),
                ("pane", t.bg_pane),
                ("raised", t.raised),
                ("field", t.field),
                ("overlay", t.overlay),
                ("knob", t.knob),
                ("inset", t.bg_inset),
                ("hover", over(t.hover, t.bg_chrome)),
                ("selected", over(t.selected, t.bg_chrome)),
                (
                    "edge",
                    over(t.edge, if t.dark { t.overlay } else { t.bg_pane }),
                ),
                ("float", over(t.border_float, t.overlay)),
            ];
            let cells: Vec<String> = row
                .iter()
                .map(|(k, c)| format!("{k}={}", hex(*c)))
                .collect();
            println!(
                "{:<20} {} a: hover {:.3} sel {:.3} edge {:.3} float {:.3} gain {} rim_out {}",
                p.id,
                cells.join(" "),
                t.hover.a,
                t.selected.a,
                t.edge.a,
                t.border_float.a,
                t.shadow_gain,
                t.outside_rim
            );
        }
    }

    // A selected row in a list that has the keys takes a little of the
    // accent, and still reads as selected, on the chrome and the pane.
    #[test]
    fn a_focused_selection_leans_toward_the_accent() {
        for p in PALETTES {
            let t = derive(p, None);
            for under in [t.bg_chrome, t.bg_pane] {
                let plain = over(t.selected, under);
                let lit = over(t.selected_focused, under);
                let tinted = over(t.accent.opacity(0.18), plain);
                let off = (0..3)
                    .map(|i| (rgb_of(lit)[i] - rgb_of(tinted)[i]).abs())
                    .max()
                    .unwrap();
                assert!(off <= 1, "{}: {lit:?} {tinted:?}", p.id);
                assert!(contrast(lit, under) > 1.1, "{}", p.id);
            }
        }
    }

    // The keyboard's ring goes around controls on the chrome, the pane,
    // dialogs and input wells, and has to stand out at 3:1 from each, in
    // every theme and with every accent of the theme's own. Around a filled
    // accent button, which the ring's own color would melt into, a gap in
    // the button's text color comes between them (controls::ring), so that
    // gap has to stand out from the fill too.
    #[test]
    fn the_focus_ring_shows_on_every_surface_in_every_theme() {
        let accents = [None]
            .into_iter()
            .chain(AccentChoice::ALL.iter().copied().map(Some));
        for accent in accents {
            for p in PALETTES {
                let t = derive(p, accent);
                let id = p.id;
                assert!(t.focus_ring.a >= 1., "{id}: the ring is see-through");
                for s in [
                    t.bg_chrome,
                    t.bg_pane,
                    t.bg_elevated,
                    t.bg_inset,
                    t.raised,
                    t.field,
                    t.overlay,
                ] {
                    let ratio = contrast(t.focus_ring, s);
                    assert!(ratio >= 3. - 1e-3, "{id} {accent:?}: ring {ratio:.2} < 3");
                }
                let ratio = contrast(t.accent_fg, t.accent);
                assert!(ratio >= 3., "{id} {accent:?}: gap on accent {ratio:.2}");
            }
        }
    }

    // A menu's highlighted line is the neutral selected fill over the menu,
    // whichever accent was picked, with its words, icon and keys in their
    // own colors: they read there as text does, and the line still shows.
    #[test]
    fn a_menus_highlighted_line_reads_in_every_theme_and_accent() {
        let accents = [None]
            .into_iter()
            .chain(AccentChoice::ALL.iter().copied().map(Some));
        for accent in accents {
            for p in PALETTES {
                let t = derive(p, accent);
                let id = p.id;
                let lit = over(t.selected, t.overlay);
                assert_eq!(
                    lit,
                    over(derive(p, None).selected, t.overlay),
                    "{id}: tinted"
                );
                for (what, ink, floor) in [
                    ("line", t.text_primary, 4.5),
                    ("closing line", t.danger_text, 4.5),
                    ("icon", t.text_secondary, 3.),
                    ("keys", t.text_muted, 3.),
                ] {
                    let ratio = contrast(ink, lit);
                    assert!(ratio >= floor, "{id} {accent:?}: {what} {ratio:.2}");
                }
                assert_ne!(
                    rgb_of(lit),
                    rgb_of(t.overlay),
                    "{id}: lit line can't be seen"
                );
            }
        }
    }

    #[test]
    fn the_window_edge_is_opaque_and_stands_off_the_sidebar() {
        for p in PALETTES {
            let t = derive(p, None);
            let edge = t.window_edge();
            assert!(edge.a > 0.999, "{}: {}", p.id, edge.a);
            assert_ne!(rgb_of(edge), rgb_of(t.bg_chrome), "{}", p.id);
        }
    }

    // A lit row (the inbox's) is the accent with every word on it in
    // accent_fg, a tag's faint wash of accent_fg included.
    #[test]
    fn a_lit_row_reads_in_every_theme() {
        for p in PALETTES {
            let t = derive(p, None);
            let wash = over(t.accent_fg.opacity(0.18), t.accent);
            let ratio = contrast(t.accent_fg, wash);
            assert!(ratio >= 3.0, "{}: tag on a lit row {ratio:.2}", p.id);
        }
    }

    // A palette's selected row is the neutral lifted one (controls::row),
    // and everything on it keeps its own color: the
    // title, path and age, a matched letter, a found word on its highlight,
    // and the status marks. The title holds 4.5 there, a found word (in
    // semibold on its highlight) 3.5, the quieter words 3, and the status
    // marks, whose shapes say it too, 2.25, as on the sidebar's open row.
    #[test]
    fn a_palettes_selected_row_reads_in_every_theme() {
        for p in PALETTES {
            let t = derive(p, None);
            let id = p.id;
            {
                let row = over(t.selected, t.overlay);
                for (what, ink, floor) in [
                    ("title", t.text_primary, 4.5),
                    ("path", t.text_secondary, 3.),
                    ("age", t.text_muted, 3.),
                    ("matched letter", t.accent_text, 3.),
                    ("waiting mark", t.warn, 2.25),
                    ("failed mark", t.danger, 2.25),
                ] {
                    let ratio = contrast(ink, row);
                    assert!(ratio >= floor, "{id}: {what} {ratio:.2}");
                }
                let found = crate::ui::picker::found_style(&t);
                let under = over(found.background_color.expect("a highlight"), row);
                let ink = found.color.expect("a found word has a color");
                let ratio = contrast(ink, under);
                assert!(ratio >= 3.5, "{id}: found word {ratio:.2}");
            }
        }
    }

    #[test]
    fn the_window_shadow_is_soft_in_every_theme() {
        for p in PALETTES {
            let t = derive(p, None);
            let ink = t.window_shadow();
            assert!(ink.a > 0.15 && ink.a < 0.4, "{}: {}", p.id, ink.a);
            assert!(rgb_of(ink) == rgb_of(t.shadow), "{}", p.id);
        }
    }

    // The values the design was checked with (tokens.json from the reference
    // script), for three themes that exercise each branch: kennel dark,
    // nord's chrome lighter than its pane, gruvbox light's faint selection
    // taking its accent. Text and status colors also read on the raised,
    // field and overlay planes now, which lifts kennel dark's muted text and
    // nord's secondary, muted, placeholder and danger a few steps; the open
    // row's second line, hints and asleep names read at 4.5:1, asleep
    // names on a switcher row under the pointer too, which lifts those
    // again.
    #[test]
    fn tokens_match_the_reference_script() {
        let keys = [
            "bg_chrome",
            "bg_elevated",
            "bg_inset",
            "text_secondary",
            "text_muted",
            "text_placeholder",
            "accent",
            "accent_fg",
            "ok",
            "warn",
            "danger",
            "working",
            "asleep_text",
            "term_selection_bg",
        ];
        let expected: [(&str, [&str; 14]); 3] = [
            (
                "kennel-dark",
                [
                    "#181825", "#272738", "#1b1c29", "#a6adc8", "#a6adc8", "#8d91a9", "#cba6f7",
                    "#1e1e2e", "#a6e3a1", "#f9e2af", "#f38ba8", "#cba6f7", "#aeb3cb", "#45475a",
                ],
            ),
            (
                "nord",
                [
                    "#3a4150", "#424959", "#313642", "#c1c8d3", "#c1c8d3", "#b8bfcc", "#88c0d0",
                    "#2e3440", "#a3be8c", "#ebcb8b", "#de7c84", "#88c0d0", "#d8dfee", "#4c566a",
                ],
            ),
            (
                "gruvbox-light",
                [
                    "#f2e5bc", "#fefbee", "#f5f2e6", "#63574d", "#63574d", "#6e644d", "#076678",
                    "#ffffff", "#79740e", "#b57614", "#9d0006", "#076678", "#605848", "#bcc9b2",
                ],
            ),
        ];
        for (id, values) in expected {
            let t = derive(palettes::by_id(id).unwrap(), None);
            let got = [
                t.bg_chrome,
                t.bg_elevated,
                t.bg_inset,
                t.text_secondary,
                t.text_muted,
                t.text_placeholder,
                t.accent,
                t.accent_fg,
                t.ok,
                t.warn,
                t.danger,
                t.working,
                t.asleep_text,
                t.terminal.selection_bg,
            ];
            for ((key, want), c) in keys.iter().zip(values).zip(got) {
                let (want, got) = (parse(want), rgb_of(c));
                let off = (0..3).map(|i| (want[i] - got[i]).abs()).max().unwrap();
                assert!(off <= 1, "{id} {key}: want {want:?}, got {got:?}");
            }
        }
    }

    // kennel's own themes keep today's look where the derivation does not
    // mean to change it.
    #[test]
    fn kennel_light_keeps_its_colors_and_gains_a_visible_selection() {
        let t = light();
        assert_eq!(t.id, THEME_LIGHT);
        assert!(!t.dark);
        for (c, want) in [
            (t.bg_chrome, "#e6e9ef"),
            (t.text_primary, "#2b2d42"),
            (t.text_secondary, "#4c4f69"),
            // Porchlight as ember ink, the waiting color too, with white
            // on it; the ink for work going on, the blue for done; and a
            // grey selection, untinted.
            (t.accent, "#a85400"),
            (t.accent_fg, "#ffffff"),
            (t.warn, "#a85400"),
            (t.working, "#2b2d42"),
            (t.done, "#1e66f5"),
            (t.danger, "#c4123a"),
            (t.terminal.selection_bg, "#c2c6d2"),
        ] {
            let (want, got) = (parse(want), rgb_of(c));
            assert!(
                (0..3).all(|i| (want[i] - got[i]).abs() <= 1),
                "{want:?} {got:?}"
            );
        }
    }

    // kennel black is black behind everything you look at for long: the
    // window's pane, the sidebar and the terminal. Only what floats (menus,
    // dialogs) and the input wells sit a step off it, to show their edges.
    // It keeps kennel's porchlight, lamplight, pilot and flare.
    #[test]
    fn kennel_black_is_true_black_in_kennels_colors() {
        let t = derive(palettes::by_id("kennel-black").unwrap(), None);
        let kennel = derived(THEME_DARK);
        for (what, c) in [
            ("pane", t.bg_pane),
            ("sidebar", t.bg_chrome),
            ("terminal", t.terminal.background),
        ] {
            assert_eq!(rgb_of(c), [0, 0, 0], "{what}");
        }
        assert_eq!(t.terminal.query.bg.r, 0);
        assert!(t.dark && rgb_of(t.bg_elevated) != [0, 0, 0]);
        for (what, black, own) in [
            ("porchlight", t.accent, kennel.accent),
            ("waiting", t.warn, kennel.warn),
            ("lamplight", t.working, kennel.working),
            ("pilot", t.ok, kennel.ok),
            ("flare", t.danger, kennel.danger),
            ("chalk", t.text_primary, kennel.text_primary),
        ] {
            assert_eq!(rgb_of(black), rgb_of(own), "{what}");
        }
    }

    #[test]
    fn palette_ids_are_unique_and_kebab_case() {
        let mut seen = std::collections::HashSet::new();
        for p in PALETTES {
            assert!(seen.insert(p.id), "{} twice", p.id);
            let kebab = !p.id.starts_with('-')
                && !p.id.ends_with('-')
                && !p.id.contains("--")
                && p.id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            assert!(kebab, "{}", p.id);
        }
        assert_eq!(PALETTES.len(), 33);
        assert_eq!(PALETTES.iter().filter(|p| p.dark).count(), 22);
        assert_eq!(PALETTES[0].id, THEME_DARK);
        // The gallery shows kennel black right after kennel's own.
        assert_eq!(PALETTES[1].id, "kennel-black");
        assert!(palettes::by_id(THEME_LIGHT).is_some());
    }

    // The site's drawings of the app wear kennel light and kennel
    // (site/app/globals.css), so its solid colors are the ones derive
    // gives, the fills flattened onto the sidebar as the app draws them.
    // The light primary button is the site's orange this way: a
    // screenshot of it in Display P3 reads #a0561c, the same #a85400. The
    // logos' colors there are logos.rs's
    // the_site_draws_the_logos_as_the_app_does. Only a crate packaged
    // without the site skips this; a checkout whose site lost the file
    // fails.
    #[test]
    fn the_site_wears_the_apps_colors() {
        let site = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../site");
        if !site.is_dir() {
            return;
        }
        let css = std::fs::read_to_string(site.join("app/globals.css"))
            .expect("site/app/globals.css, which the site's drawings of the app read");
        let drawings = &css[css.find("--app-side").unwrap()..];
        let (light, dark) = drawings.split_at(drawings.find(".dark {").unwrap());
        for (block, id) in [(light, "kennel-light"), (dark, "kennel")] {
            let t = derive(palettes::by_id(id).unwrap(), None);
            let side = t.bg_chrome;
            for (name, c) in [
                ("--app-side", side),
                ("--app-bg", t.bg_pane),
                ("--app-overlay", t.overlay),
                ("--app-fg", t.text_primary),
                ("--app-muted", t.text_muted),
                ("--app-asleep", t.asleep_text),
                ("--app-hover", over(t.hover, side)),
                ("--app-selected", over(t.selected, side)),
                ("--app-warn", t.warn),
                // The waiting pill on a row: its fill on the sidebar, and
                // its words, which reach 4.5:1 on it.
                ("--app-warn-pill-fill", over(t.warn_soft, side)),
                ("--app-warn-pill", t.warn_pill_text),
                ("--app-working", t.working),
                ("--app-accent", t.accent),
                ("--app-ok", t.ok),
                ("--app-danger", t.danger),
            ] {
                let start = block.find(&format!("{name}:")).unwrap() + name.len() + 1;
                let written = block[start..].split(';').next().unwrap().trim();
                assert_eq!(parse(written), rgb_of(c), "{id}: {name} is {written}");
            }
        }
        // A finished turn you haven't seen wears the app's done blue in
        // the site's drawings too, dark and light.
        for (block, id) in [(light, "kennel-light"), (dark, "kennel")] {
            let t = derive(palettes::by_id(id).unwrap(), None);
            let start = block.find("--app-unseen:").unwrap() + "--app-unseen:".len();
            let written = block[start..].split(';').next().unwrap().trim();
            assert_eq!(
                parse(written),
                rgb_of(t.done),
                "{id}: --app-unseen is {written}"
            );
        }
    }

    // Busy and your move sit side by side in the sidebar, so their hues
    // stay WORKING_APART apart in every theme and accent (gruvbox's orange
    // spinner was 25 degrees from its yellow waiting), and working is a
    // status color that shows on every plane.
    #[test]
    fn working_never_looks_like_waiting() {
        let accents = [None]
            .into_iter()
            .chain(AccentChoice::ALL.iter().copied().map(Some));
        for accent in accents {
            for p in PALETTES {
                let t = derive(p, accent);
                let apart = hue_dist(t.working, t.warn);
                // A near-white working (kennel's lamplight) has no hue to
                // clash with: it reads apart from a colored waiting by itself.
                assert!(
                    apart >= super::WORKING_APART || chroma(t.working) < 0.04,
                    "{} {accent:?}: {apart:.0} degrees",
                    p.id
                );
                for s in [t.bg_chrome, t.bg_pane, t.overlay] {
                    let ratio = contrast(t.working, s);
                    assert!(
                        ratio >= 3. - 1e-3,
                        "{} {accent:?}: working {ratio:.2}",
                        p.id
                    );
                }
            }
        }
        // Gruvbox dark's spinner leaves its orange accent for the blue.
        let t = derive(palettes::by_id("gruvbox-dark").unwrap(), None);
        assert!(rgb_of(t.working) != rgb_of(t.accent));
        assert!(hue_dist(t.working, t.warn) >= super::WORKING_APART);
    }

    // Gruvbox light's accent is its faded blue, which reads as text on every
    // surface and stays far from the amber of waiting, so it keeps the
    // marker and the working spinner for itself.
    #[test]
    fn gruvbox_lights_accent_reads_clearly() {
        let t = derive(palettes::by_id("gruvbox-light").unwrap(), None);
        assert_eq!(rgb_of(t.accent), [0x07, 0x66, 0x78]);
        for s in [t.bg_chrome, t.bg_pane, t.bg_elevated] {
            let ratio = contrast(t.accent, s);
            assert!(ratio >= 4.5, "accent {ratio:.2} < 4.5");
        }
        assert!(hue_dist(t.accent, t.warn) >= 30.);
        for c in [t.marker, t.working, t.accent_text] {
            assert_eq!(rgb_of(c), rgb_of(t.accent));
        }
    }

    // Amber is for waiting on you only: neither "you are here", rows
    // picked to act on together nor the done dot wear the waiting color,
    // in any theme.
    #[test]
    fn only_waiting_wears_the_waiting_color() {
        for p in PALETTES {
            let t = derive(p, None);
            for (what, c) in [
                ("marker", t.marker),
                ("done", t.done),
                ("picked", t.picked),
                ("picked_edge", t.picked_edge),
            ] {
                let apart = hue_dist(c, t.warn);
                assert!(
                    apart >= 30. || chroma(c) < 0.04,
                    "{}: {what} {apart:.0} degrees from waiting",
                    p.id
                );
            }
        }
        // kennel's porchlight accent leaves the marker and a pick to the
        // text color, in the dark and in the light; a violet accent keeps
        // them.
        for kennel in [derived(THEME_DARK).clone(), light()] {
            assert_eq!(rgb_of(kennel.marker), rgb_of(kennel.text_primary));
            assert_eq!(rgb_of(kennel.picked_edge), rgb_of(kennel.text_primary));
        }
        let violet = derive(palettes::by_id("catppuccin-latte").unwrap(), None);
        assert_eq!(rgb_of(violet.marker), rgb_of(violet.accent));
    }

    // Finished and unseen has a hue of its own in every theme and accent,
    // apart from waiting, an error and working, where the dots sit side by
    // side in the sidebar.
    #[test]
    fn done_reads_apart_from_every_other_state() {
        let accents = [None]
            .into_iter()
            .chain(AccentChoice::ALL.iter().map(|&a| Some(a)));
        let mut close = Vec::new();
        for p in PALETTES {
            for accent in accents.clone() {
                let t = derive(p, accent);
                if !done_apart(t.done, t.warn, t.danger, t.working) {
                    close.push(format!("{} {accent:?}", p.id));
                }
            }
        }
        assert!(close.is_empty(), "{close:?}");
        // kennel's own dark is its blue.
        let kennel = derived(THEME_DARK);
        let blue = palettes::by_id(THEME_DARK).unwrap().term.ansi[4];
        assert_eq!(rgb_of(kennel.done), rgb_of(hex(blue)));
    }

    #[test]
    fn an_accent_of_your_own_comes_from_the_theme() {
        let nord = palettes::by_id("nord").unwrap();
        let own = derive(nord, None);
        let green = derive(nord, Some(AccentChoice::Green));
        assert!(own.accent != green.accent);
        let want = oklab(hex(nord.term.ansi[2]));
        let got = oklab(green.accent);
        // Only its lightness may move, to stay readable.
        assert!((want[1] - got[1]).abs() < 0.01 && (want[2] - got[2]).abs() < 0.01);
    }

    #[test]
    fn unknown_themes_fall_back_to_kennels_own() {
        let prefs = Prefs {
            theme: ThemeChoice::System,
            theme_dark: "gone".into(),
            theme_light: "solarized-light".into(),
            ..Prefs::default()
        };
        assert_eq!(resolve(&prefs, WindowAppearance::Dark).id, THEME_DARK);
        assert_eq!(
            resolve(&prefs, WindowAppearance::Light).id,
            "solarized-light"
        );
        let light = Prefs {
            theme: ThemeChoice::Light,
            theme_light: "gone".into(),
            ..prefs.clone()
        };
        assert_eq!(resolve(&light, WindowAppearance::Dark).id, THEME_LIGHT);
        let dark = Prefs {
            theme: ThemeChoice::Dark,
            theme_dark: "nord".into(),
            ..prefs
        };
        assert_eq!(resolve(&dark, WindowAppearance::Light).id, "nord");
        assert_eq!(derived("gone").id, THEME_DARK);
        assert_eq!(derived("nord").id, "nord");
    }
}
