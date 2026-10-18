use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use kennel::paths::tilde;
use kennel::sessions::{self, Session};
use kennel::state::TabSpec;
use kennel::text::age;

use super::controls::{Kind, key_button, start};
use super::forms::{dialog_body, dialog_footer};
use super::library::{View, local_day};
use super::marks;
use super::style::{H_LIST_ROW, R_MD, S2, S6, S10, S12, Type, TypeExt};
use super::theme::{self, MONO_12, Tokens};
use super::toasts::Note;
use super::workspace::{Overlay, Workspace};
use crate::actions::PickSessions;
use crate::platform;

// Pick up where you left off: once a day, as kennel starts, the sessions
// worked in since yesterday (or since kennel last ran, if earlier) that no
// tab has, with a key to bring them all back asleep, one to pick from them
// in the library, and esc. Never on a first run, where the welcome lists
// the newest sessions, and never with no tabs, where it shows too.

// Sessions brought back at most; the rest stay a key away in the library.
const OFFER: usize = 8;
// Listed in the offer, newest first.
const LISTED: usize = 5;
// Never further back than this, however long kennel was away.
const BACK: Duration = Duration::from_secs(7 * 86_400);
// A tab closed this soon before its session was last written was closed on
// purpose: the program writes a last line or two as it stops.
const CLOSE_SLACK: Duration = Duration::from_secs(60);
// The folder column in the offer's rows.
const FOLDER: f32 = 120.;
const AGE: f32 = 36.;
const WEEKDAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

pub struct PickUp {
    // Newest first, at most OFFER.
    sessions: Vec<Session>,
    total: usize,
    said: String,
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
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { sessions::scan_since(&accounts, since) })
                .await;
            let _ = this.update(cx, |this, cx| this.show_pick_up(found, today, cx));
        })
        .detach();
    }

    // The offer, if anything is left to offer once the sessions with a tab,
    // the ones still being written somewhere else and the ones you closed
    // on purpose are left out. It waits for nothing: with a dialog already
    // up, it doesn't show at all today.
    pub(super) fn show_pick_up(
        &mut self,
        found: Vec<Session>,
        today: i64,
        cx: &mut Context<Workspace>,
    ) {
        let offer = self.left_off(found);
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
        };
        self.if_shown(cx, move |this, window, cx| {
            if this.overlay.is_some() {
                return;
            }
            this.prefs.picked_up_on = Some(today);
            this.save_prefs();
            this.open_overlay(Overlay::PickUp(pick_up), window, cx);
        });
    }

    fn left_off(&self, found: Vec<Session>) -> Vec<Session> {
        let closed_on_purpose = |s: &Session| {
            self.kennel.closed.iter().any(|c| {
                c.tab.session.as_deref() == Some(s.id.as_str())
                    && c.closed_at() + CLOSE_SLACK >= s.modified
            })
        };
        found
            .into_iter()
            .filter(|s| self.kennel.with_session(&s.id).is_none())
            .filter(|s| !s.is_live() && !closed_on_purpose(s))
            .collect()
    }

    // Enter: every offered session gets a tab, asleep, after the tab you are
    // on, which stays the one shown. Nothing starts until you go to one.
    pub(super) fn pick_up_all(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::PickUp(offer)) = self.overlay.take() else {
            return;
        };
        let sessions = offer.sessions.clone();
        self.leave(Overlay::PickUp(offer), cx);
        let active = self.kennel.tab().map(|t| t.id);
        let listed = self.kennel.closed.len();
        let mut added = 0;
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
                agent: None,
                note: None,
                pinned: false,
                screen: None,
            };
            self.kennel.insert(spec, Some(session.title.clone()));
            added += 1;
        }
        if let Some(index) = active.and_then(|id| self.kennel.index_of(id)) {
            self.kennel.active = index;
        }
        if self.kennel.closed.len() != listed
            && let Err(err) = self.kennel.save_closed()
        {
            self.toast(format!("could not save closed tabs: {err}"), true, cx);
        }
        self.save(cx);
        self.read_branches(cx);
        self.focus_active(window, cx);
        let text = match added {
            1 => "1 session back in the sidebar, asleep".to_string(),
            n => format!("{n} sessions back in the sidebar, asleep"),
        };
        self.notice(Note::Done, text, None, cx);
        cx.notify();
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
        let rows = offer.sessions.iter().take(LISTED).map(|s| {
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
        let more = offer.total.saturating_sub(LISTED);
        let all = if offer.total > OFFER {
            format!("open the newest {OFFER}")
        } else if offer.total == 1 {
            "open it".to_string()
        } else {
            "open them all".to_string()
        };
        let open = key_button("pick-up-all", &all, "enter", Kind::Primary, &t)
            .on_click(cx.listener(|this, _, window, cx| this.pick_up_all(window, cx)));
        let pick = key_button("pick-up-pick", "pick", "p", Kind::Secondary, &t)
            .on_click(cx.listener(|this, _, window, cx| this.pick_up_pick(window, cx)));
        let later = key_button("pick-up-later", "not now", "esc", Kind::Ghost, &t)
            .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)));
        dialog_body("pick up where you left off", None, &t)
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
                    .child("they come back asleep, so nothing starts until you go to one"),
            )
            .child(dialog_footer().child(later).child(pick).child(open))
            .on_action(
                cx.listener(|this, _: &PickSessions, window, cx| this.pick_up_pick(window, cx)),
            )
            .into_any_element()
    }
}

fn more_line(more: usize, t: &Tokens) -> Div {
    div()
        .mt(px(S6))
        .px(px(S10))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(format!("and {more} more in the library"))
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

// "yesterday you worked in 4 sessions", from how many days ago each one
// was last written, newest first.
fn said(ages: &[i64], oldest_weekday: &str, count: usize) -> String {
    let newest = ages.first().copied().unwrap_or(0);
    let oldest = ages.last().copied().unwrap_or(0);
    let when = match (oldest, newest) {
        (..=0, _) => "earlier today".to_string(),
        (1, 1) => "yesterday".to_string(),
        (1, _) => "since yesterday".to_string(),
        (2..=5, _) => format!("since {oldest_weekday}"),
        _ => "this past week".to_string(),
    };
    let sessions = if count == 1 { "session" } else { "sessions" };
    format!("{when} you worked in {count} {sessions}")
}

#[cfg(test)]
mod tests {
    use super::said;

    #[test]
    fn the_offer_says_when_in_plain_words() {
        assert_eq!(
            said(&[1, 1, 1, 1], "monday", 4),
            "yesterday you worked in 4 sessions"
        );
        assert_eq!(
            said(&[0], "monday", 1),
            "earlier today you worked in 1 session"
        );
        assert_eq!(
            said(&[0, 1], "monday", 2),
            "since yesterday you worked in 2 sessions"
        );
        assert_eq!(
            said(&[1, 3], "friday", 5),
            "since friday you worked in 5 sessions"
        );
        assert_eq!(
            said(&[0, 6], "monday", 9),
            "this past week you worked in 9 sessions"
        );
    }
}
