use std::borrow::Cow;
use std::panic::resume_unwind;
use std::thread::{self, JoinHandle};

use gpui_kit::{AssetSource, Result, SharedString};

use crate::platform::fonts;
use crate::terminal;

pub const CLAUDE: &str = "kennel/claude.svg";
pub const CODEX: &str = "kennel/codex.svg";
pub const SHELL: &str = "kennel/shell.svg";
pub const CROSS: &str = "kennel/cross.svg";
pub const SPINNER: &str = "kennel/spinner.svg";
// Lucide's, but not among the icons gpui-kit bundles.
pub const FOLDER_PLUS: &str = "kennel/folder-plus.svg";
pub const MINUS: &str = "kennel/minus.svg";
pub const GIT_BRANCH: &str = "kennel/git-branch.svg";
pub const HISTORY: &str = "kennel/history.svg";
pub const KEYBOARD: &str = "kennel/keyboard.svg";
pub const PENCIL: &str = "kennel/pencil.svg";
pub const TRASH: &str = "kennel/trash.svg";
pub const FOLDER_OUTPUT: &str = "kennel/folder-output.svg";
pub const MONITOR: &str = "kennel/monitor.svg";
pub const LIST_CHECKS: &str = "kennel/list-checks.svg";
pub const PIN: &str = "kennel/pin.svg";
pub const PIN_OFF: &str = "kennel/pin-off.svg";
pub const NOTE: &str = "kennel/sticky-note.svg";
pub const POWER: &str = "kennel/power.svg";
pub const CODE: &str = "kennel/code.svg";
pub const USER: &str = "kennel/user-round.svg";

// kennel's own marks are drawn on the pixel grid of the size they are shown
// at, so their strokes stay 1.5 px. The Lucide icons kennel carries are
// stroked 1.5 on their 24 grid, and everything else is gpui-kit's Lucide set,
// thinned to match as it loads (thin).
const OWN: &[(&str, &[u8])] = &[
    (CLAUDE, include_bytes!("../assets/icons/claude.svg")),
    (CODEX, include_bytes!("../assets/icons/codex.svg")),
    (SHELL, include_bytes!("../assets/icons/shell.svg")),
    (CROSS, include_bytes!("../assets/icons/cross.svg")),
    (SPINNER, include_bytes!("../assets/icons/spinner.svg")),
    (
        FOLDER_PLUS,
        include_bytes!("../assets/icons/folder-plus.svg"),
    ),
    (MINUS, include_bytes!("../assets/icons/minus.svg")),
    (GIT_BRANCH, include_bytes!("../assets/icons/git-branch.svg")),
    (HISTORY, include_bytes!("../assets/icons/history.svg")),
    (KEYBOARD, include_bytes!("../assets/icons/keyboard.svg")),
    (PENCIL, include_bytes!("../assets/icons/pencil.svg")),
    (TRASH, include_bytes!("../assets/icons/trash.svg")),
    (
        FOLDER_OUTPUT,
        include_bytes!("../assets/icons/folder-output.svg"),
    ),
    (MONITOR, include_bytes!("../assets/icons/monitor.svg")),
    (
        LIST_CHECKS,
        include_bytes!("../assets/icons/list-checks.svg"),
    ),
    (PIN, include_bytes!("../assets/icons/pin.svg")),
    (PIN_OFF, include_bytes!("../assets/icons/pin-off.svg")),
    (NOTE, include_bytes!("../assets/icons/sticky-note.svg")),
    (POWER, include_bytes!("../assets/icons/power.svg")),
    (CODE, include_bytes!("../assets/icons/code.svg")),
    (USER, include_bytes!("../assets/icons/user-round.svg")),
];

// The color emoji family names and titles fall back to: on Linux kennel's
// own, which it carries (see platform/linux/fonts.rs), elsewhere the
// system's.
pub const EMOJI_FAMILY: &str = fonts::EMOJI_FAMILY;

// The wordmark's face: Funnel Sans (SIL OFL 1.1, see
// assets/fonts/FunnelSans-OFL.txt), the brand's, in the one weight the
// sidebar's header draws it in. Everything else is set in the system's own
// interface font (theme::ui_font), so nothing more is carried.
pub const WORDMARK_FAMILY: &str = "Funnel Sans";
const WORDMARK_FONT: &[u8] = include_bytes!("../assets/fonts/FunnelSans-Medium.ttf");

// The families installed once kennel's own are in. Listing every font takes
// about 50 ms on a Mac, so it is done once, on a thread of its own while
// gpui-kit starts (main.rs), and both the terminal's family and the
// interface's (theme::init) are picked from that one list.
pub struct Installed {
    listing: Option<JoinHandle<Vec<String>>>,
    names: Vec<String>,
}

impl Installed {
    pub fn get(&mut self) -> &[String] {
        if let Some(listing) = self.listing.take() {
            self.names = listing.join().unwrap_or_else(|panic| resume_unwind(panic));
        }
        &self.names
    }
}

// The fonts kennel carries, then a start on listing what is installed now
// that they are.
pub fn load_fonts(cx: &mut gpui_kit::App) -> Installed {
    if let Err(err) = cx
        .text_system()
        .add_fonts(vec![Cow::Borrowed(WORDMARK_FONT)])
    {
        eprintln!("kennel-desktop: couldn't load the wordmark's font: {err}");
    }
    if !fonts::BUNDLED.is_empty() {
        let bundled = fonts::BUNDLED.iter().map(|f| Cow::Borrowed(*f)).collect();
        if let Err(err) = cx.text_system().add_fonts(bundled) {
            eprintln!("kennel-desktop: couldn't load the emoji font: {err}");
        }
    }
    let text = cx.text_system().clone();
    let listing = thread::Builder::new()
        .name("kennel-fonts".into())
        .spawn(move || text.all_font_names());
    match listing {
        Ok(listing) => Installed {
            listing: Some(listing),
            names: Vec::new(),
        },
        Err(_) => Installed {
            listing: None,
            names: cx.text_system().all_font_names(),
        },
    }
}

// The terminal's family, from what is installed: `wanted` (the settings')
// where it is.
pub fn pick_terminal_family(wanted: &str, installed: &mut Installed) {
    terminal::pick_family(wanted, || installed.get().to_vec());
}

pub struct Assets;

// Lucide draws its icons with a 2 px stroke on a 24 px grid. At the 16 and
// 18 px kennel shows them that is a shade heavier than the system's own
// symbols beside 14 px text, and 1.5 read thin and faint, so 1.75: about
// 1.2 px at 16, the same as kennel's own on the 24 px grid, so every icon
// is one weight. An icon drawn in fills has no stroke to change.
const LUCIDE_STROKE: &str = r#"stroke-width="2""#;
const STROKE: &str = r#"stroke-width="1.75""#;

fn thin(svg: Cow<'static, [u8]>) -> Cow<'static, [u8]> {
    match std::str::from_utf8(&svg) {
        Ok(text) if text.contains(LUCIDE_STROKE) => {
            Cow::Owned(text.replace(LUCIDE_STROKE, STROKE).into_bytes())
        }
        _ => svg,
    }
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match OWN.iter().find(|(own, _)| *own == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => Ok(gpui_kit::assets::Assets.load(path)?.map(thin)),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(
            OWN.iter()
                .map(|(own, _)| *own)
                .filter(|own| own.starts_with(path))
                .map(SharedString::from),
        );
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_stroked_alike() {
        // gpui-kit's, as they load.
        for path in [
            "icons/search.svg",
            "icons/check.svg",
            "icons/chevron-down.svg",
        ] {
            let svg = Assets.load(path).unwrap().unwrap();
            let text = std::str::from_utf8(&svg).unwrap();
            assert!(text.contains(STROKE), "{path}");
            assert!(!text.contains(LUCIDE_STROKE), "{path}");
        }
        // kennel's own, as they are written. The spinner's spokes are drawn
        // for the 10 px it is shown at, a whole pixel there.
        for (path, bytes) in OWN.iter().filter(|(path, _)| *path != SPINNER) {
            let text = std::str::from_utf8(bytes).unwrap();
            assert!(!text.contains(LUCIDE_STROKE), "{path}");
        }
        // A file with no Lucide stroke is passed on as it is.
        let fill = Cow::Borrowed(&b"<svg fill=\"#000\"/>"[..]);
        assert!(matches!(thin(fill), Cow::Borrowed(_)));
    }
}
