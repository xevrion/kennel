// Pinned tabs: a group of their own at the top of the sidebar, above the
// folders, in their own order. Pinning is in the tab menu, or a drag onto
// the pinned tabs; unpinning, or a drag into a folder or below the pins,
// puts the tab back.

use gpui_kit::*;

use super::controls::icon;
use super::sidebar::{Drop, LINE, Placed, ROW, ROW_GAP};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::assets::PIN;

impl Workspace {
    // Letting a tab go over a pinned row pins it there: before that row in
    // its upper half, after it in its lower half.
    pub(super) fn pin_drop(&self, id: u64, index: usize, middle: Pixels, under: &Placed) -> Drop {
        let k = &self.kennel;
        if middle < under.top + under.height / 2. {
            return Drop::Pinned {
                before: Some(k.tabs[index].id),
                line: under.top - (ROW_GAP + LINE) / 2.,
            };
        }
        let before = k.tabs[index + 1..]
            .iter()
            .take_while(|t| t.spec.pinned)
            .find(|t| t.id != id)
            .map(|t| t.id);
        Drop::Pinned {
            before,
            line: under.top + ROW + (ROW_GAP - LINE) / 2.,
        }
    }
}

pub(super) const PIN_MARK: f32 = 12.;

// The small pin on a pinned row's first line, before the program's mark.
// The active row keeps it too, before its buttons: with one pinned tab it
// is all that says the tab is pinned.
pub(super) fn pin_mark(tab: &Tab, color: Hsla) -> Option<Svg> {
    tab.spec.pinned.then(|| icon(PIN, PIN_MARK, color))
}
