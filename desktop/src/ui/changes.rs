// What an agent left uncommitted in its tab's folder, on the row's second
// line: "+120 −30, 4 files" (kennel::changes). git runs for it, so it is
// read only when something may have changed it, never on a timer: a turn
// ending, a tab coming into sight, the window coming back to the front, a
// folder's branch changing, a commit from "Commit by session", and the
// setting turned on. One read per folder however many tabs are in it, one
// folder after another, off the UI thread.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use kennel::changes::{self, Count};
use kennel::provider::Provider;

use super::controls::list_tooltip;
use super::workspace::Workspace;
use crate::app::Tab;

// How long git may take for one folder before the row says "Not counted".
const LIMIT: Duration = Duration::from_secs(2);
// The most files the row's tooltip names; the rest are "and 12 more".
const TIP_FILES: usize = 12;

#[derive(Default)]
pub struct Changes {
    // Shared, so a row's tooltip holds the count without copying it.
    by_dir: HashMap<PathBuf, Rc<Count>>,
    // Folders asked about while a read was going, read next.
    wanted: BTreeSet<PathBuf>,
    reading: Option<Task<()>>,
}

impl Changes {
    pub fn of(&self, tab: &Tab) -> Option<&Rc<Count>> {
        shows(tab).then(|| self.by_dir.get(&tab.spec.cwd)).flatten()
    }
}

// Only claude and codex tabs: a shell's folder is yours, not an agent's.
fn shows(tab: &Tab) -> bool {
    matches!(tab.spec.provider, Provider::Claude | Provider::Codex)
}

// The row's tooltip, its lines worked out only when it shows, not on
// every frame the row is drawn.
pub(super) fn tooltip(count: Rc<Count>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| list_tooltip(title(&count), tip(&count))(window, cx)
}

fn title(count: &Count) -> String {
    match count {
        Count::Uncounted => "Changes not counted".into(),
        _ => match count.files().len() {
            1 => "1 file not committed yet".into(),
            n => format!("{n} files not committed yet"),
        },
    }
}

// Each file with its lines, new ones marked.
pub(super) fn tip(count: &Count) -> Vec<String> {
    let files = count.files();
    if files.is_empty() {
        let secs = LIMIT.as_secs();
        return vec![format!("Git took longer than {secs} seconds to count them")];
    }
    let mut lines: Vec<String> = files
        .iter()
        .take(TIP_FILES)
        .map(|c| {
            let lines = match (c.added, c.removed) {
                (Some(a), Some(r)) => [("+", a), ("\u{2212}", r)]
                    .into_iter()
                    .filter(|(_, n)| *n > 0)
                    .map(|(sign, n)| format!("{sign}{n}"))
                    .collect::<Vec<_>>()
                    .join(" "),
                _ => "binary".into(),
            };
            let new = if c.new { ", new" } else { "" };
            match lines.is_empty() {
                true => format!("{}{new}", c.path),
                false => format!("{}  {lines}{new}", c.path),
            }
        })
        .collect();
    if files.len() > TIP_FILES {
        lines.push(format!("and {} more", files.len() - TIP_FILES));
    }
    lines
}

impl Workspace {
    // The folder of the tab with this id, read again.
    pub(super) fn tab_changes(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let dir = self.kennel.by_id(id).map(|t| t.spec.cwd.clone());
        self.read_changes(dir, cx);
    }

    // The tabs you can see, read again: the window is back in front.
    pub(super) fn changes_in_sight(&mut self, cx: &mut Context<Workspace>) {
        let dirs: Vec<PathBuf> = (0..self.kennel.tabs.len())
            .filter(|&i| self.kennel.in_sight(i))
            .map(|i| self.kennel.tabs[i].spec.cwd.clone())
            .collect();
        self.read_changes(dirs, cx);
    }

    // Every tab's folder in `top` and below, after something changed what
    // is committed there.
    pub(super) fn changes_under(&mut self, top: &Path, cx: &mut Context<Workspace>) {
        let dirs: Vec<PathBuf> = (self.kennel.tabs.iter())
            .map(|t| t.spec.cwd.clone())
            .filter(|dir| dir.starts_with(top))
            .collect();
        self.read_changes(dirs, cx);
    }

    // Folders no claude or codex tab is in are left out, so a shell's
    // folder never costs a git process.
    pub(super) fn read_changes(
        &mut self,
        dirs: impl IntoIterator<Item = PathBuf>,
        cx: &mut Context<Workspace>,
    ) {
        // The count shows only on a row's second line: with one line, git
        // isn't run for it at all.
        if !self.prefs.row_changes || !self.prefs.two_line_rows {
            return;
        }
        let agents: HashSet<&PathBuf> = (self.kennel.tabs.iter())
            .filter(|t| shows(t))
            .map(|t| &t.spec.cwd)
            .collect();
        let dirs: Vec<PathBuf> = dirs.into_iter().filter(|d| agents.contains(d)).collect();
        self.changes.wanted.extend(dirs);
        self.next_changes(cx);
    }

    fn next_changes(&mut self, cx: &mut Context<Workspace>) {
        if self.changes.reading.is_some() || self.changes.wanted.is_empty() {
            return;
        }
        let dirs = std::mem::take(&mut self.changes.wanted);
        self.changes.reading = Some(cx.spawn(async move |this, cx| {
            let read: Vec<(PathBuf, Option<Count>)> = cx
                .background_spawn(async move {
                    dirs.into_iter()
                        .map(|dir| {
                            let count = changes::count(&dir, LIMIT);
                            (dir, count)
                        })
                        .collect()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.changes.reading = None;
                if this.changes_read(read) {
                    cx.notify();
                }
                this.next_changes(cx);
            });
        }));
    }

    // Whether a row shows something else now. A folder no tab is in any
    // more is forgotten.
    fn changes_read(&mut self, read: Vec<(PathBuf, Option<Count>)>) -> bool {
        let before = self.changes.by_dir.clone();
        for (dir, count) in read {
            match count {
                Some(count) => self.changes.by_dir.insert(dir, Rc::new(count)),
                None => self.changes.by_dir.remove(&dir),
            };
        }
        let dirs: HashSet<&PathBuf> = self.kennel.tabs.iter().map(|t| &t.spec.cwd).collect();
        self.changes.by_dir.retain(|dir, _| dirs.contains(dir));
        before != self.changes.by_dir
    }

    // Turned off, nothing is kept or shown; on, every agent tab is read.
    pub(super) fn set_row_changes(&mut self, on: bool, cx: &mut Context<Workspace>) {
        self.prefs.row_changes = on;
        self.save_prefs();
        self.changes_shown(cx);
    }

    // The second line on or off, which is where the count shows.
    pub(super) fn set_two_line_rows(&mut self, on: bool, cx: &mut Context<Workspace>) {
        self.prefs.two_line_rows = on;
        self.save_prefs();
        self.changes_shown(cx);
    }

    // Read every agent tab's folder once the count can show, and keep
    // nothing while it can't.
    pub(super) fn changes_shown(&mut self, cx: &mut Context<Workspace>) {
        if self.prefs.row_changes && self.prefs.two_line_rows {
            let dirs: Vec<PathBuf> = self
                .kennel
                .tabs
                .iter()
                .map(|t| t.spec.cwd.clone())
                .collect();
            self.read_changes(dirs, cx);
        } else {
            self.changes = Changes::default();
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::{Command, Stdio};

    use kennel::changes::{Changed, Count};
    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    use super::super::headless::Headless;
    use super::{TIP_FILES, tip, title};

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    fn spec(cwd: &Path, provider: Provider) -> TabSpec {
        TabSpec {
            name: Some("t".into()),
            cwd: cwd.to_path_buf(),
            provider,
            session: None,
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
            chosen_account: None,
            resume: None,
        }
    }

    fn label(h: &mut Headless, index: usize) -> Option<String> {
        h.read(|this, _, _| {
            let tab = &this.kennel.tabs[index];
            this.changes.of(tab).and_then(|c| c.label())
        })
    }

    #[test]
    fn an_agent_tab_shows_what_its_folder_left_uncommitted() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let plain = tmp.path().join("plain");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&plain).unwrap();
        git(&repo, &["init", "-q"]);
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "x"]);
        std::fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
        let mut h = Headless::new();
        h.window.update(|this, _, cx| {
            this.kennel.insert(spec(&repo, Provider::Claude), None);
            this.kennel.insert(spec(&repo, Provider::Codex), None);
            this.kennel.insert(spec(&repo, Provider::Shell), None);
            this.kennel.insert(spec(&plain, Provider::Claude), None);
            this.read_changes([repo.clone(), plain.clone()], cx);
        });
        // The foreground half lands the read; then a frame draws the rows.
        h.window.update(|_, _, _| {});
        h.window.draw();
        let index = |h: &mut Headless, provider: Provider, dir: &Path| {
            h.read(|this, _, _| {
                (this.kennel.tabs.iter())
                    .position(|t| t.spec.provider == provider && t.spec.cwd == dir)
                    .unwrap()
            })
        };
        let claude = index(&mut h, Provider::Claude, &repo);
        let codex = index(&mut h, Provider::Codex, &repo);
        let shell = index(&mut h, Provider::Shell, &repo);
        let outside = index(&mut h, Provider::Claude, &plain);
        // Both agent tabs share the one read; a shell and a folder outside
        // git show nothing.
        assert_eq!(label(&mut h, claude).as_deref(), Some("+1, 1 file"));
        assert_eq!(label(&mut h, codex).as_deref(), Some("+1, 1 file"));
        assert_eq!(label(&mut h, shell), None);
        assert_eq!(label(&mut h, outside), None);
        // Committed, the turn's end reads it again and the row goes quiet.
        git(&repo, &["commit", "-q", "-am", "y"]);
        let id = h.read(|this, _, _| this.kennel.tabs[claude].id);
        h.window.update(|this, _, cx| this.tab_changes(id, cx));
        h.window.update(|_, _, _| {});
        let clean = h
            .read(|this, _, _| (this.changes.of(&this.kennel.tabs[claude])).map(|c| (**c).clone()));
        assert_eq!(clean, Some(Count::Clean));
        // Changed again, but the setting is off: nothing read or shown.
        std::fs::write(repo.join("b.txt"), "new\n").unwrap();
        h.window
            .update(|this, _, cx| this.set_row_changes(false, cx));
        h.window.update(|this, _, cx| this.tab_changes(id, cx));
        h.window.update(|_, _, _| {});
        assert_eq!(label(&mut h, claude), None);
        // On again, every agent tab is read.
        h.window
            .update(|this, _, cx| this.set_row_changes(true, cx));
        h.window.update(|_, _, _| {});
        h.window.draw();
        assert_eq!(label(&mut h, codex).as_deref(), Some("+1, 1 file"));
        // Rows of one line have no place for the count, so git isn't run
        // for it, and turning the second line back on reads it again.
        h.window
            .update(|this, _, cx| this.set_two_line_rows(false, cx));
        h.window.update(|this, _, cx| this.tab_changes(id, cx));
        h.window.update(|_, _, _| {});
        assert_eq!(label(&mut h, claude), None);
        assert!(h.read(|this, _, _| this.changes.reading.is_none()));
        h.window
            .update(|this, _, cx| this.set_two_line_rows(true, cx));
        h.window.update(|_, _, _| {});
        h.window.draw();
        assert_eq!(label(&mut h, claude).as_deref(), Some("+1, 1 file"));
    }

    fn file(path: &str, added: Option<u64>, removed: Option<u64>, new: bool) -> Changed {
        Changed {
            path: path.into(),
            added,
            removed,
            new,
        }
    }

    #[test]
    fn the_tip_names_each_file_with_its_lines() {
        let count = Count::Changed(vec![
            file("a.rs", Some(10), Some(2), false),
            file("b.png", None, None, true),
            file("c.rs", Some(0), Some(3), false),
            file("empty", Some(0), Some(0), true),
        ]);
        assert_eq!(
            tip(&count),
            [
                "a.rs  +10 \u{2212}2",
                "b.png  binary, new",
                "c.rs  \u{2212}3",
                "empty, new"
            ]
        );
    }

    #[test]
    fn a_long_list_ends_with_how_many_more() {
        let files = (0..20)
            .map(|i| file(&format!("f{i:02}"), Some(1), Some(0), false))
            .collect();
        let tip = tip(&Count::Changed(files));
        assert_eq!(tip.len(), TIP_FILES + 1);
        assert_eq!(tip.last().unwrap(), "and 8 more");
    }

    #[test]
    fn not_counted_says_so_without_claiming_changes() {
        let count = Count::Uncounted;
        assert_eq!(title(&count), "Changes not counted");
        assert_eq!(
            tip(&count),
            ["Git took longer than 2 seconds to count them"]
        );
        assert!(!count.dirty());
    }
}
