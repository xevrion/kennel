use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::paths::folder_name;
use crate::state::{self, TabSpec, Trouble};

// Tabs closed lately, so one can come back exactly as it was: the same name,
// folder, path, program and session. Closing never deletes a transcript, so
// reopening is only resuming. They live in closed.json next to tabs.json, in
// a file of their own: an older kennel rewrites tabs.json without knowing
// about them, and never sees them at all.
const FILE: &str = "closed.json";
// Enough to undo a burst of closing, small enough to read at a glance.
pub const KEEP: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Closed {
    pub tab: TabSpec,
    // The session's own title when the tab was closed, so a tab that was
    // never renamed still has a name to show before it starts again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    // When it was closed, in seconds since 1970.
    #[serde(default)]
    pub at: u64,
}

impl Closed {
    pub fn new(tab: TabSpec, title: Option<String>) -> Closed {
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Closed { tab, title, at }
    }

    pub fn closed_at(&self) -> SystemTime {
        UNIX_EPOCH + std::time::Duration::from_secs(self.at)
    }

    // What its tab was called: your name for it, else its session's title,
    // else its folder.
    pub fn name(&self) -> String {
        match self.tab.name.as_ref().or(self.title.as_ref()) {
            Some(name) => name.clone(),
            None => folder_name(&self.tab.cwd),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Disk {
    // Newest first.
    closed: Vec<Closed>,
}

// A missing file is nothing closed. A broken one is moved aside like a
// broken tabs.json, with a message that says where it went.
pub fn load(dir: &Path) -> (Vec<Closed>, Option<Trouble>) {
    let path = dir.join(FILE);
    let text = match state::read(&path) {
        Ok(Some(text)) => text,
        Ok(None) => return (Vec::new(), None),
        Err(trouble) => return (Vec::new(), Some(trouble)),
    };
    match serde_json::from_str::<Disk>(&text) {
        Ok(mut disk) => {
            disk.closed.truncate(KEEP);
            (disk.closed, None)
        }
        Err(err) => (Vec::new(), Some(state::quarantine(&path, &err.to_string()))),
    }
}

pub fn save(dir: &Path, closed: &[Closed]) -> io::Result<()> {
    state::make_dir(dir)?;
    let disk = Disk {
        closed: closed.to_vec(),
    };
    let mut json = serde_json::to_vec_pretty(&disk)?;
    json.push(b'\n');
    state::write_whole(&dir.join(FILE), &json)
}

// Puts a closed tab first. An older entry for the same session goes, so the
// list never offers one session twice, and only the newest KEEP stay.
pub fn remember(list: &mut Vec<Closed>, closed: Closed) {
    if let Some(id) = closed.tab.session.as_deref() {
        list.retain(|c| c.tab.session.as_deref() != Some(id));
    }
    list.insert(0, closed);
    list.truncate(KEEP);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use std::fs;

    fn tab(name: &str, session: Option<&str>) -> Closed {
        Closed {
            tab: TabSpec {
                chosen_account: None,
                resume: None,
                name: Some(name.into()),
                cwd: "/".into(),
                provider: Provider::Claude,
                session: session.map(String::from),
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
            },
            title: None,
            at: 0,
        }
    }

    fn names(list: &[Closed]) -> Vec<&str> {
        list.iter().filter_map(|c| c.tab.name.as_deref()).collect()
    }

    #[test]
    fn newest_first_and_only_the_last_few() {
        let mut list = Vec::new();
        for i in 0..KEEP + 5 {
            remember(&mut list, tab(&i.to_string(), None));
        }
        assert_eq!(list.len(), KEEP);
        assert_eq!(names(&list)[0], (KEEP + 4).to_string());
        assert_eq!(names(&list)[KEEP - 1], "5");
    }

    #[test]
    fn named_like_its_tab_was() {
        let mut c = tab("mine", None);
        c.title = Some("fix the parser".into());
        c.tab.cwd = "/home/me/api".into();
        assert_eq!(c.name(), "mine");
        c.tab.name = None;
        assert_eq!(c.name(), "fix the parser");
        c.title = None;
        assert_eq!(c.name(), "api");
    }

    #[test]
    fn one_session_is_offered_once() {
        let mut list = Vec::new();
        remember(&mut list, tab("a", Some("s1")));
        remember(&mut list, tab("shell", None));
        remember(&mut list, tab("shell", None));
        remember(&mut list, tab("a again", Some("s1")));
        assert_eq!(names(&list), ["a again", "shell", "shell"]);
    }

    #[test]
    fn round_trip_and_broken_files() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), (Vec::new(), None));
        let mut list = vec![tab("a", Some("s1")), tab("b", None)];
        list[0].title = Some("fix the parser".into());
        list[0].tab.folder = Some("f1".into());
        save(tmp.path(), &list).unwrap();
        assert_eq!(load(tmp.path()), (list, None));
        assert!(!tmp.path().join("closed.json.tmp").exists());

        // Hand-written, with only what a tab needs.
        let hand = r#"{"closed":[{"tab":{"cwd":"/","provider":"shell","session":null}}]}"#;
        fs::write(tmp.path().join(FILE), hand).unwrap();
        let (list, msg) = load(tmp.path());
        assert_eq!((list.len(), list[0].at, msg), (1, 0, None));

        fs::write(tmp.path().join(FILE), "{ nope").unwrap();
        let (list, msg) = load(tmp.path());
        assert!(list.is_empty());
        assert!(msg.unwrap().text.contains("closed.json.bad"));
        assert!(tmp.path().join("closed.json.bad").exists());
    }

    #[test]
    fn a_long_hand_edited_list_is_cut_to_size() {
        let tmp = tempfile::tempdir().unwrap();
        let list: Vec<Closed> = (0..KEEP + 3).map(|i| tab(&i.to_string(), None)).collect();
        save(tmp.path(), &list).unwrap();
        assert_eq!(load(tmp.path()).0.len(), KEEP);
    }
}
