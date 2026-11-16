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
// at, so their strokes stay 1.5 px. Everything else is gpui-kit's lucide set.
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

// kennel's interface type on every system: Funnel Sans (SIL OFL 1.1, see
// assets/fonts/FunnelSans-OFL.txt), the brand's text face. One static file
// per weight the UI draws, since GPUI can't vary a variable font.
pub const UI_FAMILY: &str = "Funnel Sans";
const UI_FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/FunnelSans-Regular.ttf"),
    include_bytes!("../assets/fonts/FunnelSans-Medium.ttf"),
    include_bytes!("../assets/fonts/FunnelSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/FunnelSans-Bold.ttf"),
];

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
    let ui = UI_FONTS.iter().map(|f| Cow::Borrowed(*f)).collect();
    if let Err(err) = cx.text_system().add_fonts(ui) {
        eprintln!("kennel-desktop: could not load the interface font: {err}");
    }
    if !fonts::BUNDLED.is_empty() {
        let bundled = fonts::BUNDLED.iter().map(|f| Cow::Borrowed(*f)).collect();
        if let Err(err) = cx.text_system().add_fonts(bundled) {
            eprintln!("kennel-desktop: could not load the emoji font: {err}");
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

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match OWN.iter().find(|(own, _)| *own == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit::assets::Assets.load(path),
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
