//! The filter words in the session picker's and the library's search field
//! (kennel::filter): what they are matched against, the `file:` lookup that
//! reads transcripts off the UI thread, and the chips under the field that
//! show each word at work and take it away on a click.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::component::input::InputState;
use gpui_kit::*;
use kennel::edits::Progress;
use kennel::filter::{self, Chip, Edited, Facts, Filter};

use super::controls::{Tone, drop_badge, tooltip, tooltip_delay};
use super::overlay::SEARCH_X;
use super::style::px;
use super::style::{S4, S8};
use super::theme;
use super::workspace::{Overlay, Workspace};
use crate::platform;

// What the session search fields say while empty: one filter word as an
// example, so the rest can be found in All keys and the chips.
pub(super) const TITLES: &str = "Search by title or folder, or filter like agent:codex";

// A `file:` being read, or read: which sessions edited the file. Dropping
// it stops the read (edits::Progress).
pub(super) struct FileLookup {
    file: PathBuf,
    progress: Arc<Progress>,
    found: Option<Arc<Edited>>,
    _task: Task<()>,
}

impl Drop for FileLookup {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

impl FileLookup {
    pub(super) fn found(&self) -> Option<Arc<Edited>> {
        self.found.clone()
    }

    // How far the read has got, while it runs.
    pub(super) fn reading(&self) -> Option<String> {
        if self.found.is_some() {
            return None;
        }
        let (read, total) = self.progress.get();
        Some(reading_line(read, total))
    }
}

// Who wrote this? counts the same way: transcripts, an agent's own among
// them.
fn reading_line(read: usize, total: usize) -> String {
    match total {
        0 => "Finding the sessions that worked near the file…".to_string(),
        1 => format!("Reading {read} of 1 transcript…"),
        total => format!("Reading {read} of {total} transcripts…"),
    }
}

// Which list a lookup or a chip belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Owner {
    Picker,
    Library,
}

// The start of today where you are, for `since:today`. A clock kennel
// can't read counts the last day.
fn midnight(now: SystemTime) -> SystemTime {
    let secs = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let day = Duration::from_secs(24 * 3600);
    let Some(at) = i64::try_from(secs).ok().and_then(platform::time::local) else {
        return now.checked_sub(day).unwrap_or(UNIX_EPOCH);
    };
    let into = u64::try_from(at.hour * 3600 + at.minute * 60).unwrap_or(0) + secs % 60;
    now.checked_sub(Duration::from_secs(into))
        .unwrap_or(UNIX_EPOCH)
}

// What the filter words are matched against, apart from what `file:` read.
pub(super) struct Known {
    pub accounts: Vec<(String, PathBuf)>,
    pub now: SystemTime,
    pub today: SystemTime,
}

impl Known {
    // The query read as filter words, with an `acct:` no folder is named
    // like set aside as a warning.
    pub(super) fn filter(&self, query: &str) -> Filter {
        filter::parse(query).against(&self.accounts)
    }

    pub(super) fn facts<'a>(
        &'a self,
        home: &'a Path,
        cut: &'a [(kennel::provider::Provider, String)],
        edited: Option<&'a Edited>,
    ) -> Facts<'a> {
        Facts {
            now: self.now,
            today: self.today,
            home,
            accounts: &self.accounts,
            cut,
            edited,
        }
    }
}

impl Workspace {
    pub(super) fn known(&self) -> Known {
        let now = SystemTime::now();
        Known {
            accounts: self.kennel.account_names(),
            now,
            today: midnight(now),
        }
    }

    // Where a relative `file:` is looked for: the folder the library is
    // narrowed to, else the open tab's, else the home folder.
    pub(super) fn file_base(&self, folder: Option<&Path>) -> PathBuf {
        folder
            .map(Path::to_path_buf)
            .or_else(|| self.kennel.tab().map(|tab| tab.spec.cwd.clone()))
            .unwrap_or_else(|| self.kennel.home.clone())
    }

    fn lookup_slot(&mut self, owner: Owner) -> Option<&mut Option<FileLookup>> {
        match (&mut self.overlay, owner) {
            (Some(Overlay::Picker(picker)), Owner::Picker) => Some(&mut picker.file),
            (Some(Overlay::Library(library)), Owner::Library) => Some(&mut library.file),
            _ => None,
        }
    }

    // Reads which sessions edited `file` off the UI thread, with the cache
    // Who wrote this? keeps, unless that file is read or being read
    // already; None forgets the last one and stops its read. Once read, the
    // list is made again.
    pub(super) fn want_file(
        &mut self,
        owner: Owner,
        file: Option<PathBuf>,
        cx: &mut Context<Workspace>,
    ) {
        let Some(slot) = self.lookup_slot(owner) else {
            return;
        };
        let Some(file) = file else {
            *slot = None;
            return;
        };
        if slot.as_ref().is_some_and(|lookup| lookup.file == file) {
            return;
        }
        // The old read stops before the new one starts.
        *slot = None;
        let roots = self.kennel.accounts();
        let cache = self.who_cache.clone();
        let progress = Arc::new(Progress::default());
        let (asked, reading, path) = (progress.clone(), progress.clone(), file.clone());
        let task = cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { filter::edited(&roots, &path, &cache, &reading) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Only into the lookup it was for: a stopped read is short.
                let Some(Some(lookup)) = this.lookup_slot(owner) else {
                    return;
                };
                if !Arc::ptr_eq(&lookup.progress, &asked) || asked.stopped() {
                    return;
                }
                lookup.found = Some(Arc::new(found));
                match owner {
                    Owner::Picker => {
                        let kept = this.highlighted();
                        this.refilter(kept, cx);
                    }
                    Owner::Library => this.refilter_library(cx),
                }
                cx.notify();
            });
        });
        if let Some(slot) = self.lookup_slot(owner) {
            *slot = Some(FileLookup {
                file,
                progress,
                found: None,
                _task: task,
            });
        }
    }

    // The chips under the search field, one for each filter word at work
    // and a warning one for each kennel can't read. The row fades in when
    // the first appears.
    pub(super) fn filter_chips(
        &mut self,
        filter: &Filter,
        owner: Owner,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Div> {
        let chips = filter.chips();
        let calm = self.calm(cx);
        if chips.is_empty() {
            self.fx.chips.hide(true);
            return None;
        }
        if !self.fx.chips.shown() {
            self.fx.chips.show(calm);
            window.request_animation_frame();
        }
        let t = theme::tokens(cx).clone();
        // The `acct:` the workspace typed says where it came from.
        let typed = self.kennel.acct_word().map(|w| w.trim().to_string());
        let row = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(S4))
            .px(px(SEARCH_X))
            .pb(px(S8))
            .opacity(self.fx.chips.opacity())
            .children(chips.into_iter().enumerate().map(|(i, c)| {
                let (tone, label) = if c.bad {
                    (
                        Tone::Warn,
                        format!("Drop {}, which kennel can't read", c.text),
                    )
                } else {
                    (Tone::Neutral, format!("Drop {}", c.text))
                };
                let bad = c.bad;
                let from_space = !bad && typed.as_deref() == Some(c.text.as_str());
                let el = drop_badge(("filter-chip", i), c.text.clone(), label, tone, &t).on_click(
                    cx.listener(move |this, _, window, cx| this.drop_chip(owner, &c, window, cx)),
                );
                if bad {
                    el.tooltip(tooltip(
                        "kennel can't read this, so it filters nothing",
                        None,
                    ))
                    .tooltip_show_delay(tooltip_delay())
                } else if from_space {
                    el.tooltip(tooltip(
                        "From the workspace. Click to see every account",
                        None,
                    ))
                    .tooltip_show_delay(tooltip_delay())
                } else {
                    el
                }
            }));
        Some(row)
    }

    // A chip's x: its words go from the query, and the list is made again.
    fn drop_chip(
        &mut self,
        owner: Owner,
        chip: &Chip,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let input: Entity<InputState> = match (&self.overlay, owner) {
            (Some(Overlay::Picker(picker)), Owner::Picker) => picker.query.clone(),
            (Some(Overlay::Library(library)), Owner::Library) => library.query.clone(),
            _ => return,
        };
        let left = filter::without(input.read(cx).value().as_ref(), chip);
        input.update(cx, |query, cx| query.set_value(left, window, cx));
        match owner {
            Owner::Picker => self.refilter(None, cx),
            Owner::Library => self.refilter_library(cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::reading_line;

    #[test]
    fn the_file_lookup_says_how_far_it_has_read() {
        assert_eq!(
            reading_line(0, 0),
            "Finding the sessions that worked near the file…"
        );
        assert_eq!(reading_line(0, 1), "Reading 0 of 1 transcript…");
        assert_eq!(reading_line(12, 40), "Reading 12 of 40 transcripts…");
    }
}
