use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;
use kennel::term::{Colors, Rgb};

use crate::prefs::ThemeChoice;

// The color roles from the design spec. Views use these and nothing else;
// gpui-component's own widgets get the same values through apply().
#[derive(Clone)]
pub struct Tokens {
    pub dark: bool,
    pub bg_chrome: Hsla,
    pub bg_pane: Hsla,
    pub bg_elevated: Hsla,
    pub bg_scrim: Hsla,
    pub border_subtle: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_placeholder: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_fg: Hsla,
    pub focus_ring: Hsla,
    pub ok: Hsla,
    pub warn: Hsla,
    pub danger: Hsla,
    pub danger_fg: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub selected: Hsla,
    pub selected_hover: Hsla,
    pub selection_ui: Hsla,
    pub scrollbar_thumb: Hsla,
    pub scrollbar_thumb_hover: Hsla,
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
    // The same foreground and background as bytes, for answering the
    // programs' color queries (codex tints its input box with them).
    pub query: Colors,
}

impl Global for Tokens {}

// Paths, ages and keys are machine data, so they are set in mono; the contrast
// with the sans names separates them without a fourth color.
pub const MONO: &str = "JetBrains Mono";

// Average advances, close enough to size text before layout: JetBrains Mono
// at 12 px and the sans at 13 px.
pub const MONO_12: f32 = 7.2;
pub const UI_13: f32 = 7.;

impl Tokens {
    // Dialogs, the palette, menus, toasts and the dragged row.
    pub fn popover_shadow(&self) -> Vec<BoxShadow> {
        let (far, near) = if self.dark {
            (hex(0x00000073), hex(0x0000004d))
        } else {
            (hex(0x4c4f6926), hex(0x4c4f691a))
        };
        vec![shadow(far, 12., 32.), shadow(near, 2., 6.)]
    }
}

fn shadow(color: Hsla, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

pub fn init(cx: &mut App) {
    let appearance = cx.window_appearance();
    follow(appearance, cx);
    let family = ui_font(cx);
    Theme::global_mut(cx).font_family = family;
}

// The system sans when it can show weights, else the spec's fallbacks. GPUI
// draws one face per weight and cannot vary a variable font, so a family whose
// semibold resolves to its regular face (Adwaita Sans ships one variable file)
// would lose the active and unseen cues in the sidebar.
fn ui_font(cx: &App) -> SharedString {
    let system = Theme::global(cx).font_family.clone();
    let installed = cx.text_system().all_font_names();
    let has_weights = |family: &str| {
        let regular = cx.text_system().resolve_font(&font(family.to_string()));
        let semibold = cx.text_system().resolve_font(&Font {
            weight: FontWeight::SEMIBOLD,
            ..font(family.to_string())
        });
        regular != semibold
    };
    [system.as_ref(), "Inter", "Noto Sans"]
        .into_iter()
        .find(|family| installed.iter().any(|name| name == family) && has_weights(family))
        .map_or(system.clone(), |family| family.to_string().into())
}

// Called again when the desktop switches between light and dark.
pub fn follow(appearance: WindowAppearance, cx: &mut App) {
    let tokens = match appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => light(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark => dark(),
    };
    apply(&tokens, cx);
    cx.set_global(tokens);
}

// The settings page's choice wins over the desktop's.
pub fn choose(choice: ThemeChoice, appearance: WindowAppearance, cx: &mut App) {
    let appearance = match choice {
        ThemeChoice::System => appearance,
        ThemeChoice::Dark => WindowAppearance::Dark,
        ThemeChoice::Light => WindowAppearance::Light,
    };
    follow(appearance, cx);
}

pub fn tokens(cx: &App) -> &Tokens {
    cx.global::<Tokens>()
}

fn apply(t: &Tokens, cx: &mut App) {
    let mode = if t.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.background = t.bg_pane;
        theme.sidebar = t.bg_chrome;
        theme.popover = t.bg_elevated;
        theme.border = t.border;
        theme.input = t.border;
        theme.window_border = t.border;
        theme.foreground = t.text_primary;
        // kennel draws its own muted text; gpui-component's inputs use this
        // color only for their placeholders.
        theme.muted_foreground = t.text_placeholder;
        theme.primary = t.accent;
        theme.primary_hover = t.accent_hover;
        theme.primary_foreground = t.accent_fg;
        theme.ring = t.focus_ring;
        theme.list_hover = t.hover;
        theme.list_active = t.selected;
        theme.list_active_border = t.accent;
        theme.selection = t.selection_ui;
        theme.success = t.ok;
        theme.warning = t.warn;
        theme.danger = t.danger;
        theme.overlay = t.bg_scrim;
        theme.caret = t.text_primary;
        theme.scrollbar = transparent_black();
        theme.scrollbar_thumb = t.scrollbar_thumb;
        theme.scrollbar_thumb_hover = t.scrollbar_thumb_hover;
        theme.radius = px(6.);
        theme.radius_lg = px(10.);
        theme.font_size = px(13.);
        theme.mono_font_family = MONO.into();
        theme.mono_font_size = px(12.);
    });
}

fn hex(rgba_hex: u32) -> Hsla {
    rgba(rgba_hex).into()
}

fn solid(rgb_hex: u32) -> Hsla {
    rgb(rgb_hex).into()
}

fn bytes(rgb_hex: u32) -> Rgb {
    let [_, r, g, b] = rgb_hex.to_be_bytes();
    Rgb { r, g, b }
}

pub fn dark() -> Tokens {
    Tokens {
        dark: true,
        bg_chrome: solid(0x181825),
        bg_pane: solid(0x1e1e2e),
        bg_elevated: solid(0x24243a),
        bg_scrim: hex(0x11111b99),
        border_subtle: solid(0x262638),
        border: solid(0x313244),
        border_strong: solid(0x45475a),
        text_primary: solid(0xcdd6f4),
        text_secondary: solid(0xa6adc8),
        text_muted: solid(0x868ba5),
        text_placeholder: solid(0x6c7086),
        // Mauve, not catppuccin's pink: next to the red danger color the pink
        // read as the same hue.
        accent: solid(0xcba6f7),
        accent_hover: solid(0xd6b8f9),
        accent_fg: solid(0x1e1e2e),
        focus_ring: hex(0xcba6f7a6),
        ok: solid(0xa6e3a1),
        warn: solid(0xf9e2af),
        danger: solid(0xf38ba8),
        danger_fg: solid(0x1e1e2e),
        hover: hex(0xcdd6f40a),
        pressed: hex(0xcdd6f412),
        selected: hex(0xcdd6f414),
        selected_hover: hex(0xcdd6f41c),
        selection_ui: hex(0xcba6f740),
        scrollbar_thumb: hex(0xcdd6f41f),
        scrollbar_thumb_hover: hex(0xcdd6f433),
        terminal: TerminalColors {
            background: solid(0x1e1e2e),
            foreground: solid(0xcdd6f4),
            cursor: solid(0xf5e0dc),
            cursor_text: solid(0x11111b),
            selection_bg: solid(0x353749),
            selection_fg: solid(0xcdd6f4),
            ansi: [
                0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xa6adc8,
                0x585b70, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
            ]
            .map(solid),
            query: Colors {
                fg: bytes(0xcdd6f4),
                bg: bytes(0x1e1e2e),
            },
        },
    }
}

pub fn light() -> Tokens {
    Tokens {
        dark: false,
        bg_chrome: solid(0xe6e9ef),
        bg_pane: solid(0xeff1f5),
        bg_elevated: solid(0xffffff),
        bg_scrim: hex(0x4c4f6933),
        border_subtle: solid(0xdce0e8),
        border: solid(0xccd0da),
        border_strong: solid(0xbcc0cc),
        text_primary: solid(0x2b2d42),
        text_secondary: solid(0x4c4f69),
        text_muted: solid(0x62657c),
        text_placeholder: solid(0x8c8fa1),
        accent: solid(0x7c2fd6),
        accent_hover: solid(0x8a42dd),
        accent_fg: solid(0xffffff),
        focus_ring: hex(0x7c2fd699),
        ok: solid(0x2f8a1e),
        warn: solid(0x9a6010),
        danger: solid(0xc4123a),
        danger_fg: solid(0xffffff),
        hover: hex(0x4c4f690a),
        pressed: hex(0x4c4f6912),
        selected: hex(0x4c4f6914),
        selected_hover: hex(0x4c4f691c),
        selection_ui: hex(0x7c2fd633),
        scrollbar_thumb: hex(0x4c4f692e),
        scrollbar_thumb_hover: hex(0x4c4f694d),
        terminal: TerminalColors {
            background: solid(0xeff1f5),
            foreground: solid(0x4c4f69),
            cursor: solid(0xdc8a78),
            cursor_text: solid(0xeff1f5),
            selection_bg: solid(0xd8dae1),
            selection_fg: solid(0x4c4f69),
            ansi: [
                0x5c5f77, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xacb0be,
                0x6c6f85, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xbcc0cc,
            ]
            .map(solid),
            query: Colors {
                fg: bytes(0x4c4f69),
                bg: bytes(0xeff1f5),
            },
        },
    }
}
