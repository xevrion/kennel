// The numbers the design is built from: spacing, radii, control heights, type
// and motion. Views take them from here instead of writing their own, so the
// whole app keeps one rhythm.

use std::sync::OnceLock;
use std::time::Duration;

use gpui_kit::*;

use super::theme::mono;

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
pub const R_SM: f32 = 6.;
pub const R_SEGMENT: f32 = 8.;
pub const R_MD: f32 = 10.;
pub const R_LG: f32 = 12.;

// Control heights.
pub const H_BUTTON: f32 = 32.;
pub const H_BUTTON_MD: f32 = 28.;
pub const H_ICON_BUTTON: f32 = 24.;
pub const H_INPUT: f32 = 32.;
pub const H_SEARCH: f32 = 48.;
pub const H_KEYCAP: f32 = 18.;
pub const H_SEGMENTED: f32 = 28.;
pub const H_SEGMENT: f32 = 24.;
pub const H_TAB_ROW: f32 = 48.;
pub const H_FOLDER_ROW: f32 = 28.;
pub const H_LIST_ROW: f32 = 36.;
pub const H_HIT_ROW: f32 = 54.;
pub const H_MENU_ITEM: f32 = 28.;
pub const H_SETTING_ROW: f32 = 52.;
pub const H_SECTION: f32 = 28.;
pub const H_PANE_HEADER: f32 = 40.;
pub const H_TOAST: f32 = 44.;
pub const SWITCH_W: f32 = 32.;
pub const SWITCH_H: f32 = 18.;
pub const SWITCH_KNOB: f32 = 14.;
// Where a row's text starts, everywhere a row meets an edge.
pub const INSET_X: f32 = 12.;

// A tab's memory is worth a place on its row from this much on.
pub const MEMORY_WORTH_SHOWING: u64 = 300 * 1024 * 1024;

// Motion. Spring responses in seconds, critically damped: the sidebar, row
// glides and chevrons opening and closing; a new row or line fading in;
// dialogs and toasts fading and rising in; every fade out; the switch knob.
pub const OPEN: f32 = 0.26;
pub const CLOSE: f32 = 0.2;
pub const FADE: f32 = 0.14;
pub const ENTER: f32 = 0.2;
pub const RISE: f32 = 0.24;
pub const EXIT: f32 = 0.1;
pub const KNOB: f32 = 0.16;
// How far a dialog or toast starts below its place, how far a toast sinks on
// its way out, and how far above its place a new sidebar row starts.
pub const RISE_DIALOG: f32 = 6.;
pub const RISE_TOAST: f32 = 8.;
pub const DROP_TOAST: f32 = 4.;
pub const EASE_IN: f32 = 6.;
// The halo when a tab starts waiting on you: PULSES beats of PULSE each.
pub const PULSE: Duration = Duration::from_millis(700);
pub const PULSES: u32 = 2;
// The ring on a row you jumped to, fading once.
pub const LOCATE: Duration = Duration::from_millis(900);
// The first-run welcome, one chunk after another.
pub const STAGGER: Duration = Duration::from_millis(60);
// The spinner turns a twelfth every step.
pub const SPIN_STEP: Duration = Duration::from_millis(75);

// The type roles. Weight and size carry hierarchy before color does, and the
// color is left to the caller.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Type {
    // The welcome line and the settings title.
    Display,
    // Dialog and card titles.
    Title,
    // Section headings.
    Heading,
    // Names, menu items, labels, dialog text.
    Body,
    // The active row, button labels, the chosen segment.
    BodyStrong,
    // Descriptions, hints, tooltips, footers.
    Small,
    // Section labels, never uppercase.
    Label,
    // Paths, ages, memory, counts, commands.
    Mono,
    // Keycaps, badges, sizes on rows.
    MonoSmall,
}

impl Type {
    // Size, line height and weight.
    pub fn metrics(self) -> (f32, f32, FontWeight) {
        match self {
            Type::Display => (20., 26., FontWeight::SEMIBOLD),
            Type::Title => (15., 20., FontWeight::SEMIBOLD),
            Type::Heading => (13., 18., FontWeight::SEMIBOLD),
            Type::Body => (13., 18., FontWeight::NORMAL),
            Type::BodyStrong => (13., 18., FontWeight::MEDIUM),
            Type::Small => (12., 16., FontWeight::NORMAL),
            Type::Label => (11., 14., FontWeight::MEDIUM),
            Type::Mono => (12., 16., FontWeight::NORMAL),
            Type::MonoSmall => (11., 14., FontWeight::MEDIUM),
        }
    }

    pub fn mono(self) -> bool {
        matches!(self, Type::Mono | Type::MonoSmall)
    }
}

// The UI's sans family, picked once at startup (theme::init).
static SANS: OnceLock<SharedString> = OnceLock::new();

pub fn set_sans(family: SharedString) {
    let _ = SANS.set(family);
}

pub trait TypeExt: Styled + Sized {
    // Family, size, line height and weight for a role; not color.
    fn typ(self, role: Type) -> Self {
        let (size, line, weight) = role.metrics();
        let family = if role.mono() {
            Some(SharedString::from(mono()))
        } else {
            SANS.get().cloned()
        };
        let el = self
            .text_size(px(size))
            .line_height(px(line))
            .font_weight(weight);
        match family {
            Some(family) => el.font_family(family),
            None => el,
        }
    }
}

impl<E: Styled> TypeExt for E {}

#[cfg(test)]
mod tests {
    use super::{FontWeight, Type};

    #[test]
    fn nothing_is_set_below_eleven_px() {
        let all = [
            Type::Display,
            Type::Title,
            Type::Heading,
            Type::Body,
            Type::BodyStrong,
            Type::Small,
            Type::Label,
            Type::Mono,
            Type::MonoSmall,
        ];
        for role in all {
            let (size, line, weight) = role.metrics();
            assert!(size >= 11. && line > size, "{role:?}");
            assert!(weight.0 >= FontWeight::NORMAL.0 && weight.0 <= FontWeight::BOLD.0);
        }
    }
}
