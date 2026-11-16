use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use kennel::closed::Closed;
use kennel::paths::tilde;
use kennel::sessions::{self, Session};
use kennel::state::TabSpec;
use kennel::text::age;

use super::controls::{Kind, key_button, start};
use super::forms::{dialog_body, dialog_footer};
use super::library::{View, local_day};
use super::marks;
use super::style::px;
use super::style::{H_LIST_ROW, R_MD, S2, S6, S10, S12, Type, TypeExt};
use super::theme::{self, MONO_12, Tokens};
use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::actions::PickSessions;
use crate::platform;

// Pick up where you left off: once a day, as kennel starts, the sessions
// worked in since yesterday (or since kennel last ran, if earlier) that no
// tab has, with a key to bring them all back asleep, one to pick from them
// in the library, and esc. Never on a first run, where the welcome lists
// the newest sessions, and never with no tabs, where it shows too. Never
// once you have started typing either, so keys meant for a terminal don't
// land in it.

// Listed in the offer, newest first, and brought back by enter: what you
// see is what comes back. The rest stay a key away in the library.
const OFFER: usize = 6;
// Keys pressed this soon after the offer appears were meant for what was
// there before it, so they go on to the terminal. A comparison when a key
// comes, not a timer.
const GRACE: Duration = Duration::from_millis(600);
// Never further back than this, however long kennel was away.
const BACK: Duration = Duration::from_secs(7 * 86_400);
// A tab closed this soon before its session was last written was closed on
// purpose: the program writes a last line or two as it stops.
const CLOSE_SLACK: Duration = Duration::from_secs(60);
// The folder column in the offer's rows.
const FOLDER: f32 = 120.;
const AGE: f32 = 36.;
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub struct PickUp {
    // Newest first, at most OFFER.
    sessions: Vec<Session>,
    total: usize,
    said: String,
    // The local day it is offered on, as days since 1970.
    today: i64,
    shown: Instant,
}

impl PickUp {
    // Whether keys answer the offer yet (pick_up_early_key).
    fn settled(&self) -> bool {
        self.shown.elapsed() >= GRACE
    }
}

impl Workspace {
    // Called once as kennel starts. The scan only reads sessions written
    // since the window starts, so it is quick, and off the UI thread.
    pub(super) fn offer_pick_up(&mut self, cx: &mut Context<Workspace>) {
        if !self.prefs.pick_up || self.kennel.tabs.is_empty() {
            return;
        }
        let Some(last_run) = self.prefs.last_run else {
            return;
        };
        let now = SystemTime::now();
        let Some(today) = local_day(now) else {
            return;
        };
        if self.prefs.picked_up_on == Some(today) {
            return;
        }
        let Some(since) = window_start(now, last_run) else {
            return;
        };
        let accounts = self.kennel.accounts();
        let tabs = self.own_tabs(cx);
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let found = sessions::scan_since(&accounts, since);
                    offerable(found, platform::process::running, &tabs)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Already at work: keys pressed next are for a terminal. It
                // offers again next start.
                if !this.typed {
                    this.show_pick_up(found, today, true, cx);
                }
            });
        })
        .detach();
    }

    // The offer, if anything is left to offer once the sessions with a tab,
    // the ones still being written somewhere else and the ones you closed
    // on purpose are left out. With a dialog already up it doesn't show at
    // all today. With `wait`, a window in the background holds it until
    // you come to the window, so it never takes keys meant for a window
    // you switch to it from.
    pub(super) fn show_pick_up(
        &mut self,
        found: Vec<Session>,
        today: i64,
        wait: bool,
        cx: &mut Context<Workspace>,
    ) {
        let has_tab = |id: &str| self.kennel.with_session(id).is_some();
        let offer = left_off(found, has_tab, &self.kennel.closed);
        if offer.is_empty() {
            return;
        }
        let ages: Vec<i64> = offer
            .iter()
            .map(|s| local_day(s.modified).map_or(0, |day| today - day))
            .collect();
        let oldest = offer.last().map(|s| s.modified);
        let weekday = oldest
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| platform::time::local(d.as_secs() as i64))
            .and_then(|at| WEEKDAYS.get(at.weekday as usize).copied())
            .unwrap_or("last week");
        let said = said(&ages, weekday, offer.len());
        let pick_up = PickUp {
            total: offer.len(),
            sessions: offer.into_iter().take(OFFER).collect(),
            said,
            today,
            shown: Instant::now(),
        };
        self.if_shown(cx, move |this, window, cx| {
            if wait && !window.is_window_active() {
                this.waiting_offer = Some(pick_up);
                return;
            }
            this.present_pick_up(pick_up, window, cx);
        });
    }

    // A key pressed as the offer appears was typed at what was there
    // before it: the offer steps aside and the key goes on to the terminal,
    // so nothing typed is lost. esc still just closes it.
    pub(super) fn pick_up_early_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let early = matches!(&self.overlay, Some(Overlay::PickUp(offer)) if !offer.settled());
        if !early || event.keystroke.key == "escape" {
            return;
        }
        cx.stop_propagation();
        self.close_overlay(window, cx);
        if let Some(view) = self.kennel.tab().and_then(|t| t.view()) {
            view.update(cx, |view, cx| view.type_key(&event.keystroke, cx));
        }
    }

    // The window just became the active one: an offer held for it shows,
    // unless keys were pressed in the meantime.
    pub(super) fn pick_up_on_return(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(pick_up) = self.waiting_offer.take()
            && !self.typed
        {
            self.present_pick_up(pick_up, window, cx);
        }
    }

    fn present_pick_up(
        &mut self,
        mut pick_up: PickUp,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.overlay.is_some() {
            return;
        }
        self.prefs.picked_up_on = Some(pick_up.today);
        self.save_prefs();
        pick_up.shown = Instant::now();
        self.open_overlay(Overlay::PickUp(pick_up), window, cx);
    }

    // Takes back the tabs enter just brought back, the toast's undo. One
    // you went to, which started, stays.
    pub(super) fn unpick(
        &mut self,
        ids: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let mut removed = false;
        for id in ids {
            if self.kennel.by_id(id).is_some_and(|t| !t.awake()) {
                self.kennel.remove(id);
                self.attention.forget_tab(id);
                removed = true;
            }
        }
        if removed {
            self.save(cx);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    // Enter: every offered session gets a tab, asleep, after the tab you are
    // on, which stays the one shown. Nothing starts until you go to one.
    // The offer may have waited a while for you, so the processes running
    // now are read again first, off the UI thread, and a session another
    // claude or codex may have opened since, or that was written to since,
    // is left out (bring_back).
    pub(super) fn pick_up_all(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::PickUp(offer)) = self.overlay.take() else {
            return;
        };
        let sessions = offer.sessions.clone();
        self.leave(Overlay::PickUp(offer), cx);
        self.focus_active(window, cx);
        let tabs = self.own_tabs(cx);
        cx.spawn(async move |this, cx| {
            let offered = sessions.len();
            let free = cx
                .background_spawn(async move {
                    let running = crate::platform::process::running();
                    still_free(sessions, running.as_deref(), &tabs)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let left_out = offered - free.len();
                this.bring_back(free, left_out, cx);
            });
        })
        .detach();
    }

    // The offered sessions still free, as sleeping tabs, with `left_out`
    // the ones that weren't.
    fn bring_back(&mut self, sessions: Vec<Session>, left_out: usize, cx: &mut Context<Workspace>) {
        let active = self.kennel.tab().map(|t| t.id);
        let listed = self.kennel.closed.len();
        let mut added = Vec::new();
        for session in &sessions {
            if self.kennel.with_session(&session.id).is_some() {
                continue;
            }
            let spec = TabSpec {
                name: None,
                cwd: session.cwd.clone(),
                provider: session.provider,
                session: Some(session.id.clone()),
                folder: self.kennel.folder_for(session, None),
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
            };
            let at = self.kennel.insert(spec, Some(session.title.clone()));
            added.extend(self.kennel.tabs.get(at).map(|t| t.id));
        }
        if let Some(index) = active.and_then(|id| self.kennel.index_of(id)) {
            self.kennel.active = index;
        }
        if self.kennel.closed.len() != listed
            && let Err(err) = self.kennel.save_closed()
        {
            self.toast(format!("Could not save closed tabs: {err}"), true, cx);
        }
        self.save(cx);
        self.read_branches(cx);
        self.if_shown(cx, |this, window, cx| this.focus_active(window, cx));
        let text = brought_back(added.len(), left_out);
        let undo = (!added.is_empty()).then_some(Act::Unpick(added));
        self.notice(Note::Done, text, undo, cx);
        cx.notify();
    }

    // The p key. The dialog's surface holds the focus, so its own content is
    // not on the way to the root: the workspace takes the action.
    pub(super) fn pick_sessions(
        &mut self,
        _: &PickSessions,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.pick_up_pick(window, cx);
    }

    // p: the library by day, on the newest of them.
    pub(super) fn pick_up_pick(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::PickUp(offer)) = self.overlay.take() else {
            return;
        };
        let newest = offer.sessions.first().map(|s| s.id.clone());
        self.show_library("", View::Days, newest, window, cx);
    }

    pub(super) fn render_pick_up(&mut self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::PickUp(offer)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let now = SystemTime::now();
        let home = &self.kennel.home;
        let folder_chars = (FOLDER / MONO_12).floor() as usize;
        let rows = offer.sessions.iter().map(|s| {
            let folder = s
                .cwd
                .file_name()
                .map_or_else(|| tilde(&s.cwd, home), |n| n.to_string_lossy().into_owned());
            div()
                .flex()
                .items_center()
                .gap(px(S10))
                .h(px(H_LIST_ROW - 4.))
                .px(px(S10))
                .child(marks::provider(s.provider, t.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Body)
                        .text_color(t.text_primary)
                        .child(self.kennel.label(s).to_string()),
                )
                .child(
                    div()
                        .flex_none()
                        .max_w(px(FOLDER))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .child(start(&folder, folder_chars)),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(AGE))
                        .text_right()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .child(age(s.modified, now)),
                )
        });
        let more = offer.total.saturating_sub(offer.sessions.len());
        let all = if more > 0 {
            format!("Open these {}", offer.sessions.len())
        } else if offer.total == 1 {
            "Open it".to_string()
        } else {
            "Open them all".to_string()
        };
        let open = key_button("pick-up-all", &all, "enter", Kind::Primary, &t)
            .on_click(cx.listener(|this, _, window, cx| this.pick_up_all(window, cx)));
        let pick = key_button(
            "pick-up-pick",
            "Pick in the library",
            "p",
            Kind::Secondary,
            &t,
        )
        .on_click(cx.listener(|this, _, window, cx| this.pick_up_pick(window, cx)));
        let later = key_button("pick-up-later", "Not now", "esc", Kind::Ghost, &t)
            .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)));
        dialog_body("Pick up where you left off", None, &t)
            .child(
                div()
                    .mt(px(S6))
                    .typ(Type::Small)
                    .text_color(t.text_secondary)
                    .child(offer.said.clone()),
            )
            .child(
                div()
                    .mt(px(S12))
                    .flex()
                    .flex_col()
                    .gap(px(S2))
                    .p(px(S2))
                    .rounded(px(R_MD))
                    .bg(t.bg_inset)
                    .border_1()
                    .border_color(t.divider)
                    .children(rows),
            )
            .children((more > 0).then(|| more_line(more, &t)))
            .child(
                div()
                    .mt(px(S12))
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child("They come back asleep, so nothing starts until you go to one"),
            )
            .child(dialog_footer().child(later).child(pick).child(open))
            .into_any_element()
    }
}

fn more_line(more: usize, t: &Tokens) -> Div {
    div()
        .mt(px(S6))
        .px(px(S10))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(format!("And {more} more in the library"))
}

// What is left to offer of the sessions `found`: not the ones a tab has,
// the ones still being written somewhere else, the ones you closed on
// purpose, or the ones a program ran with nobody typing.
fn left_off(
    found: Vec<Session>,
    has_tab: impl Fn(&str) -> bool,
    closed: &[Closed],
) -> Vec<Session> {
    let closed_on_purpose = |s: &Session| {
        closed.iter().any(|c| {
            c.tab.session.as_deref() == Some(s.id.as_str())
                && c.closed_at() + CLOSE_SLACK >= s.modified
        })
    };
    found
        .into_iter()
        .filter(|s| !s.headless && !has_tab(&s.id))
        .filter(|s| !s.is_live() && !closed_on_purpose(s))
        .collect()
}

// From the start of yesterday, or from when kennel last ran if that was
// earlier, but never more than BACK ago.
fn window_start(now: SystemTime, last_run: u64) -> Option<SystemTime> {
    let secs = i64::try_from(now.duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()?;
    let at = platform::time::local(secs)?;
    // mktime takes day 0 as the month before's last.
    let yesterday = platform::time::to_unix(at.year, at.month, at.day - 1, 0, 0)?;
    let last_run = i64::try_from(last_run).ok()?;
    let start = yesterday
        .min(last_run)
        .max(secs - BACK.as_secs() as i64)
        .max(0);
    Some(UNIX_EPOCH + Duration::from_secs(start as u64))
}

// What the offer may list of the sessions `found` since its window starts.
// A session whose folder is gone can't start again, and one another claude
// or codex may have open would end up with two writers, so neither is
// offered. The processes (`running`, platform::process::running outside
// the tests) are read only when something is left to look at. Off the UI
// thread.
fn offerable(
    mut found: Vec<Session>,
    running: impl FnOnce() -> Option<Vec<platform::Running>>,
    tabs: &platform::OwnTabs,
) -> Vec<Session> {
    found.retain(|s| s.cwd.is_dir());
    if !found.is_empty() {
        let running = running();
        super::elsewhere::keep_free(&mut found, running.as_deref(), tabs);
    }
    found
}

// What enter brings back of the offered `sessions`: the ones nothing wrote
// to since sessions::LIVE ago, as their transcripts say now, and that no
// claude or codex in `running` may have open. Off the UI thread: it stats
// each transcript.
fn still_free(
    sessions: Vec<Session>,
    running: Option<&[platform::Running]>,
    tabs: &platform::OwnTabs,
) -> Vec<Session> {
    let mut free: Vec<Session> = sessions
        .into_iter()
        .map(super::elsewhere::fresh)
        .filter(|s| !s.is_live())
        .collect();
    super::elsewhere::keep_free(&mut free, running, tabs);
    free
}

// The toast once enter brought sessions back: how many, and how many were
// left out because something else may have opened or written them since
// the offer showed.
fn brought_back(added: usize, left_out: usize) -> String {
    let count = |n: usize| match n {
        1 => "1 session".to_string(),
        n => format!("{n} sessions"),
    };
    let left = |n: usize| {
        let it = if n == 1 { "it" } else { "they" };
        format!("{} left out: {it} may be open elsewhere now", count(n))
    };
    match (added, left_out) {
        (added, 0) => format!("{} back, asleep", count(added)),
        (0, n) => left(n),
        (added, n) => format!("{} back, asleep. {}", count(added), left(n)),
    }
}

// "yesterday you worked in 4 sessions", from how many days ago each one
// was last written, newest first.
fn said(ages: &[i64], oldest_weekday: &str, count: usize) -> String {
    let newest = ages.first().copied().unwrap_or(0);
    let oldest = ages.last().copied().unwrap_or(0);
    let when = match (oldest, newest) {
        (..=0, _) => "Earlier today".to_string(),
        (1, 1) => "Yesterday".to_string(),
        (1, _) => "Since yesterday".to_string(),
        (2..=5, _) => format!("Since {oldest_weekday}"),
        _ => "This past week".to_string(),
    };
    let sessions = if count == 1 { "session" } else { "sessions" };
    format!("{when} you worked in {count} {sessions}")
}

#[cfg(test)]
mod tests {
    use super::super::elsewhere::went_on;
    use super::super::workspace::Overlay;
    use super::{BACK, PickUp, brought_back, left_off, offerable, said, still_free, window_start};

    #[test]
    fn the_toast_says_how_many_came_back_and_how_many_were_left_out() {
        assert_eq!(brought_back(1, 0), "1 session back, asleep");
        assert_eq!(brought_back(3, 0), "3 sessions back, asleep");
        assert_eq!(
            brought_back(0, 1),
            "1 session left out: it may be open elsewhere now"
        );
        assert_eq!(
            brought_back(2, 2),
            "2 sessions back, asleep. 2 sessions left out: they may be open elsewhere now"
        );
    }
    use crate::platform;
    use kennel::closed::Closed;
    use kennel::provider::Provider;
    use kennel::sessions::Session;
    use kennel::state::TabSpec;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn session(id: &str, hours: u64) -> Session {
        Session {
            provider: Provider::Claude,
            id: id.into(),
            cwd: "/home/me/api".into(),
            title: id.into(),
            modified: SystemTime::now() - Duration::from_secs(hours * 3600),
            config: "/home/me/.claude".into(),
            path: format!("/home/me/.claude/projects/api/{id}.jsonl").into(),
            headless: false,
            version: None,
        }
    }

    fn closed(id: &str, hours: u64) -> Closed {
        let tab = TabSpec {
            name: None,
            cwd: "/home/me/api".into(),
            provider: Provider::Claude,
            session: Some(id.into()),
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
        };
        let mut c = Closed::new(tab, None);
        c.at -= hours * 3600;
        c
    }

    #[test]
    fn the_offer_leaves_out_tabs_live_closed_and_headless_sessions() {
        let mut printed = session("printed", 5);
        printed.headless = true;
        let found = vec![
            session("live", 0),
            session("tabbed", 2),
            session("closed", 3),
            session("closed-then-worked", 4),
            printed,
            session("left", 6),
        ];
        // "closed" was closed after its last line, "closed-then-worked" a
        // while before it, from another terminal.
        let gone = [closed("closed", 3), closed("closed-then-worked", 10)];
        let ids: Vec<_> = left_off(found, |id| id == "tabbed", &gone)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, ["closed-then-worked", "left"]);
    }

    #[test]
    fn enter_leaves_out_what_was_written_to_or_opened_since_the_offer() {
        let dir = tempfile::tempdir().unwrap();
        // Written a moment ago, though the offer saw it hours old.
        let mut written = session("written", 3);
        written.path = dir.path().join("written.jsonl");
        std::fs::write(&written.path, "{}\n").unwrap();
        let mut taken = session("taken", 3);
        taken.cwd = "/home/me/web".into();
        let sessions = vec![written, session("quiet", 3), taken];
        let tabs = platform::OwnTabs {
            kennel: 10,
            on: Default::default(),
        };
        let claude = platform::Running {
            pid: 30,
            ppid: 1,
            name: "claude".into(),
            args: Some(vec!["claude".into()]),
            cwd: Some("/home/me/web".into()),
        };
        let ids: Vec<_> = still_free(sessions, Some(&[claude]), &tabs)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, ["quiet"]);
    }

    #[test]
    fn the_offer_leaves_out_what_another_program_may_have_or_a_folder_that_went() {
        let root = tempfile::tempdir().unwrap();
        let (app, web) = (root.path().join("app"), root.path().join("web"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&web).unwrap();
        let at = |id: &str, cwd: &std::path::Path| Session {
            cwd: cwd.into(),
            ..session(id, 5)
        };
        let found = vec![
            at("held", &app),
            at("free", &web),
            at("gone", &root.path().join("gone")),
        ];
        let tabs = platform::OwnTabs {
            kennel: 10,
            on: Default::default(),
        };
        let claude = platform::Running {
            pid: 30,
            ppid: 1,
            name: "claude".into(),
            args: Some(vec!["claude".into()]),
            cwd: Some(app.clone()),
        };
        let ids: Vec<_> = offerable(found, || Some(vec![claude]), &tabs)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, ["free"]);
        // Without the list of processes nothing is offered.
        assert!(offerable(vec![at("free", &web)], || None, &tabs).is_empty());
        // Nothing left once the folders are looked at: no process is read.
        let gone = vec![at("gone", &root.path().join("gone"))];
        assert!(offerable(gone, || panic!("read the processes"), &tabs).is_empty());
    }

    #[test]
    fn the_offer_coming_up_by_itself_is_not_you_going_on() {
        let offer = Overlay::PickUp(PickUp {
            sessions: Vec::new(),
            total: 0,
            said: String::new(),
            today: 0,
            shown: std::time::Instant::now(),
        });
        assert!(!went_on(false, Some(&offer)));
        assert!(went_on(true, Some(&offer)));
        assert!(went_on(false, Some(&Overlay::Help)));
        assert!(!went_on(false, None));
        assert!(went_on(true, None));
    }

    #[test]
    fn the_window_starts_at_yesterday_or_the_last_run_within_a_week() {
        let now = SystemTime::now();
        let secs = now.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let at = platform::time::local(secs as i64).unwrap();
        let today = platform::time::to_unix(at.year, at.month, at.day, 0, 0).unwrap() as u64;
        let start = |last_run: u64| {
            window_start(now, last_run)
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
        };
        // Ran an hour ago: from yesterday's midnight, a day or so before
        // today's (a clock change makes it 23 or 25 hours).
        let yesterday = start(secs - 3600);
        assert!(yesterday < today && today - yesterday <= 25 * 3600);
        assert!(today - yesterday >= 23 * 3600);
        // Last ran three days ago: from then.
        assert_eq!(start(secs - 3 * 86_400), secs - 3 * 86_400);
        // A month away: a week back at most.
        assert_eq!(start(secs - 30 * 86_400), secs - BACK.as_secs());
    }

    #[test]
    fn the_offer_says_when_in_plain_words() {
        assert_eq!(
            said(&[1, 1, 1, 1], "Monday", 4),
            "Yesterday you worked in 4 sessions"
        );
        assert_eq!(
            said(&[0], "Monday", 1),
            "Earlier today you worked in 1 session"
        );
        assert_eq!(
            said(&[0, 1], "Monday", 2),
            "Since yesterday you worked in 2 sessions"
        );
        assert_eq!(
            said(&[1, 3], "Friday", 5),
            "Since Friday you worked in 5 sessions"
        );
        assert_eq!(
            said(&[0, 6], "Monday", 9),
            "This past week you worked in 9 sessions"
        );
    }
}
