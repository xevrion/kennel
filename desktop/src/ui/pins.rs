// Pinned tabs: a group of their own at the top of the sidebar, above the
// folders, in their own order. Pinning is in the tab menu, or a drag onto
// the pinned tabs; unpinning, or a drag into a folder or below the pins,
// puts the tab back.

use gpui_kit::*;

use super::controls::icon;
use super::sidebar::{Drop, LINE, Placed, ROW, ROW_GAP};
use super::style::px;
use super::workspace::Workspace;
use crate::app::Tab;
use crate::assets::PIN;

impl Workspace {
    // Letting a tab go over a pinned row pins it there: before that row in
    // its upper half, after it in its lower half.
    pub(super) fn pin_drop(
        &self,
        ids: &[u64],
        index: usize,
        middle: Pixels,
        under: &Placed,
    ) -> Drop {
        let k = &self.kennel;
        if middle < under.top + under.height / 2. {
            return Drop::Pinned {
                before: Some(k.tabs[index].id),
                line: under.top - px((ROW_GAP + LINE) / 2.),
            };
        }
        let before = k.tabs[index + 1..]
            .iter()
            .take_while(|t| t.spec.pinned)
            .find(|t| !ids.contains(&t.id))
            .map(|t| t.id);
        Drop::Pinned {
            before,
            line: under.top + px(ROW + (ROW_GAP - LINE) / 2.),
        }
    }
}

pub(super) const PIN_MARK: f32 = super::style::ICON_SM;

// The small pin right after a pinned tab's name, filling the line up to the
// program's mark or the active row's buttons. It stays on the active row:
// with one pinned tab it is all that says the tab is pinned, and kept away
// from the buttons it doesn't read as one.
pub(super) fn pin_mark(tab: &Tab, color: Hsla) -> Option<Div> {
    (tab.spec.pinned).then(|| {
        div()
            .flex()
            .flex_1()
            .items_center()
            .child(icon(PIN, PIN_MARK, color))
    })
}
