// "Commit by session", from "Who wrote this?": the uncommitted changes in
// the open project's checkout split into one commit per session that made
// them, and one for the lines no session wrote (kennel::commits). The plan
// is worked out off the UI thread and shown first; the commits are made
// only when you press the button, on the branch that is out, with nothing
// pushed and your files left as they are.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::commits::{self, Plan, Problem, Tangle};
use kennel::edits::Progress;
use kennel::paths::tilde;

use super::controls::{
    Kind, Size, check_row, divider, empty_state, key_button, key_button_off, ringed, section_label,
    sheet_footer,
};
use super::marks;
use super::style::px;
use super::style::{
    DISABLED, H_SEARCH, ICON_SM, R_CARD, R_XS, S2, S4, S6, S8, S12, S16, Type, TypeExt,
};
use super::theme::{Elevation, Tokens};
use super::who_wrote;
use super::workspace::{Overlay, Workspace};
use crate::commits as cli;
use crate::keys;

// The files each commit lists before "N more files", which opens the rest:
// a reformatted tree puts thousands in one commit.
const FILES_SHOWN: usize = 8;

pub struct Commits {
    folder: PathBuf,
    stage: Stage,
    progress: Arc<Progress>,
    // The box under the plan: each message ends with your Signed-off-by.
    signoff: bool,
    scroll: ScrollHandle,
    // The lists opened past their first FILES_SHOWN: a commit's, by its
    // place in the plan, and the files left out.
    opened: HashSet<Listing>,
    _task: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Listing {
    Commit(usize),
    LeftOut,
}

enum Stage {
    Planning,
    Ready(Arc<Plan>),
    Committing(Arc<Plan>),
    // Its heading, why, and the places a tangled plan can't split.
    Failed(&'static str, String, Vec<Tangle>),
}

impl Commits {
    // Reading transcripts or running git: a spinner turns.
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Planning | Stage::Committing(_))
    }
}

// Going back or closing stops a read still going.
impl Drop for Commits {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

impl Workspace {
    // The finder's button: the plan for the project it lists.
    pub(super) fn plan_commits(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Who(view)) = &mut self.overlay else {
            return;
        };
        let Some(folder) = view.root.clone() else {
            return;
        };
        let roots = self.kennel.accounts();
        let cache = self.who_cache.clone();
        let progress = Arc::new(Progress::default());
        let asked = progress.clone();
        let dir = folder.clone();
        let task = cx.spawn(async move |this, cx| {
            let reading = asked.clone();
            let planned = cx
                .background_spawn(async move { commits::plan(&roots, &dir, &cache, &reading) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Who(view)) = &mut this.overlay
                    && let Some(c) = &mut view.commits
                    && Arc::ptr_eq(&c.progress, &asked)
                {
                    c.stage = match planned {
                        Ok(plan) => Stage::Ready(Arc::new(plan)),
                        Err(problem) => failed(&problem, false),
                    };
                    cx.notify();
                }
            });
        });
        view.commits = Some(Commits {
            folder,
            stage: Stage::Planning,
            progress,
            signoff: false,
            scroll: ScrollHandle::new(),
            opened: HashSet::new(),
            _task: Some(task),
        });
        window.focus(&self.overlay_focus, cx);
        cx.notify();
    }

    // Enter or the button: the commits, made off the UI thread.
    pub(super) fn make_commits(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Who(view)) = &mut self.overlay else {
            return;
        };
        let Some(c) = &mut view.commits else {
            return;
        };
        let Stage::Ready(plan) = &c.stage else {
            return;
        };
        let mut plan = Plan::clone(plan);
        plan.signoff = c.signoff;
        let plan = Arc::new(plan);
        c.stage = Stage::Committing(plan.clone());
        let asked = c.progress.clone();
        // Detached, so going back or closing the page never stops it
        // halfway; what it made is said in a toast either way.
        cx.spawn(async move |this, cx| {
            let doing = plan.clone();
            let made = cx
                .background_spawn(async move { commits::commit(&doing, None) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let mine = matches!(&this.overlay, Some(Overlay::Who(view))
                    if view.commits.as_ref().is_some_and(|c| Arc::ptr_eq(&c.progress, &asked)));
                match made {
                    Ok(made) => {
                        // Made whether or not the page is still up.
                        if mine && let Some(Overlay::Who(view)) = &mut this.overlay {
                            view.commits = None;
                        }
                        let said = cli::done(&plan, &made);
                        this.changes_under(&plan.top, cx);
                        if made.stale.is_some() {
                            // Stays up as long as an error: there is
                            // something to do before the next commit.
                            this.toast(said, true, cx);
                        } else {
                            this.done(said, cx);
                        }
                    }
                    Err(problem) => {
                        if mine
                            && let Some(Overlay::Who(view)) = &mut this.overlay
                            && let Some(c) = &mut view.commits
                        {
                            c.stage = failed(&problem, true);
                        } else {
                            this.toast(
                                format!("Nothing was committed: {}", problem.message()),
                                true,
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // The box under the plan, ticked or cleared while the plan waits for
    // you (KENNEL_DEMO `signoff` presses it too).
    pub(super) fn toggle_signoff(&mut self, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Who(view)) = &mut self.overlay
            && let Some(c) = &mut view.commits
            && matches!(c.stage, Stage::Ready(_))
        {
            c.signoff = !c.signoff;
            cx.notify();
        }
    }

    pub(super) fn render_commits(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let Some(Overlay::Who(view)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let Some(c) = &view.commits else {
            return Empty.into_any_element();
        };
        let home = &self.kennel.home;
        let title = match &c.stage {
            Stage::Ready(plan) | Stage::Committing(plan) => match plan.commits.len() {
                1 => format!("1 Commit on {}", plan.branch),
                n => format!("{n} Commits on {}", plan.branch),
            },
            _ => "Commit by Session".into(),
        };
        let top = div()
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .gap(px(S2))
            .min_h(px(H_SEARCH))
            .px(px(S16))
            .py(px(S8))
            .child(
                div()
                    .typ(Type::Title)
                    .text_color(t.text_primary)
                    .child(title),
            )
            .child(
                div()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(format!(
                        "The changes not committed yet in {}, one commit per session that made them",
                        tilde(&c.folder, home)
                    )),
            );
        let body = match &c.stage {
            // The same page who wrote this shows while it reads.
            Stage::Planning => who_wrote::reading(&c.progress, t),
            Stage::Ready(plan) => self
                .commit_list(plan, Some(c.signoff), c, t, cx)
                .into_any_element(),
            // The plan being made says whether it is signed off.
            Stage::Committing(plan) => self.commit_list(plan, None, c, t, cx).into_any_element(),
            Stage::Failed(_, _, tangles) if !tangles.is_empty() => {
                tangle_list(tangles, &c.scroll, t).into_any_element()
            }
            Stage::Failed(heading, ..) => {
                centered(empty_state("icons/git-branch.svg", *heading, "", t)).into_any_element()
            }
        };
        let back = key_button(
            "commits-back",
            "Back",
            &keys::fixed("escape"),
            Kind::Ghost,
            t,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            this.who_escape(window, cx);
        }));
        let action = match &c.stage {
            Stage::Ready(plan) => Some(
                key_button(
                    "commits-make",
                    &make_label(plan),
                    &keys::fixed("enter"),
                    Kind::Primary,
                    t,
                )
                .on_click(cx.listener(|this, _, _, cx| this.make_commits(cx))),
            ),
            Stage::Committing(_) => Some(key_button_off(
                "commits-make",
                "Committing…",
                &keys::fixed("enter"),
                Kind::Primary,
                Size::Md,
                t,
            )),
            _ => None,
        };
        let note = match &c.stage {
            Stage::Failed(_, err, _) => div()
                .typ(Type::Small)
                .text_color(t.danger_text)
                .child(err.clone()),
            _ => match self.at_work_in(&c.folder) {
                Some(who) => div()
                    .typ(Type::Small)
                    .text_color(t.warn_text)
                    .child(format!(
                        "{who} is still at work: if it changes one of these files first, nothing is committed"
                    )),
                None => div()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child("Nothing is pushed, and your files stay as they are"),
            },
        };
        let buttons = [back.into_any_element()]
            .into_iter()
            .chain(action.map(IntoElement::into_any_element))
            .collect();
        let footer = sheet_footer(note, buttons);
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(top)
            .child(divider(false, t))
            .child(body)
            .child(divider(false, t))
            .child(footer)
            .into_any_element()
    }

    // `signoff` is the box's state while it can still be ticked, None once
    // the commits are being made.
    fn commit_list(
        &self,
        plan: &Plan,
        signoff: Option<bool>,
        c: &Commits,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let scroll = &c.scroll;
        let opened = &c.opened;
        let now = SystemTime::now();
        let rows = plan.commits.iter().enumerate().map(|(i, c)| {
            let (shown, more) = cut(c.files.len(), opened.contains(&Listing::Commit(i)));
            let mark = match &c.by {
                Some(by) => marks::provider_at(by.session.provider, ICON_SM, t.text_secondary, t)
                    .into_any_element(),
                None => div().size(px(ICON_SM)).into_any_element(),
            };
            let files = c.files.iter().take(shown).map(|f| {
                div()
                    .flex()
                    .gap(px(S8))
                    .typ(Type::MonoSmall)
                    .text_color(t.text_secondary)
                    .child(div().min_w_0().truncate().child(f.path.clone()))
                    .child(
                        div()
                            .flex_none()
                            .typ(Type::Caption)
                            .text_color(t.text_muted)
                            .child(cli::count(f)),
                    )
            });
            // Each commit is a card, raised off the sheet as a run of
            // settings is: its subject, who it is by, and its files.
            div()
                .id(("commit", i))
                .flex()
                .flex_col()
                .gap(px(S2))
                .px(px(S12))
                .py(px(S8))
                .rounded(px(R_CARD))
                .bg(t.raised)
                .shadow(t.shadow(Elevation::Raised))
                .child(
                    div().flex().items_center().gap(px(S6)).child(mark).child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::BodyStrong)
                            .text_color(t.text_primary)
                            .child(cli::subject(&c.message).to_string()),
                    ),
                )
                .child(
                    div()
                        .pl(px(ICON_SM + S6))
                        .flex()
                        .flex_col()
                        .gap(px(S2))
                        .child(
                            div()
                                .mb(px(S4))
                                .typ(Type::Caption)
                                .text_color(t.text_muted)
                                .child(cli::author(c, now)),
                        )
                        .children(files)
                        .children(more.map(|n| more_files(Listing::Commit(i), n, t, cx))),
                )
        });
        // Built now, as the left-out list's "more" takes `cx` too.
        let rows: Vec<_> = rows.collect();
        let (left_shown, left_more) = cut(plan.left_out.len(), opened.contains(&Listing::LeftOut));
        let left = (!plan.left_out.is_empty()).then(|| {
            div()
                .px(px(S12))
                .pt(px(S8))
                .flex()
                .flex_col()
                .gap(px(S2))
                .child(section_label("Left as they are, new files no session wrote", t).pl_0())
                .children(plan.left_out.iter().take(left_shown).map(|p| {
                    div()
                        .typ(Type::MonoSmall)
                        .text_color(t.text_secondary)
                        .truncate()
                        .child(p.clone())
                }))
                .children(left_more.map(|n| more_files(Listing::LeftOut, n, t, cx)))
        });
        scrolled(
            div()
                .id("commits-list")
                .size_full()
                .flex()
                .flex_col()
                .gap(px(S8))
                .p(px(S16))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children(rows)
                .children(left)
                .child(self.commit_options(plan, signoff, t, cx)),
            scroll,
        )
    }

    // Under the plan: what happens with the checkout's hooks, and the box
    // that signs each message off.
    fn commit_options(
        &self,
        plan: &Plan,
        signoff: Option<bool>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let words = "Sign off each commit";
        let on = signoff.unwrap_or(plan.signoff);
        let tick = check_row(div().id("commits-signoff"), words, on, signoff.is_some(), t)
            .typ(Type::Small)
            .text_color(t.text_secondary)
            .child(words)
            .when(signoff.is_some(), |el| {
                el.on_click(cx.listener(|this, _, _, cx| this.toggle_signoff(cx)))
            })
            // While the commits are made it can't change: half strength,
            // as any control that can't be used is.
            .when(signoff.is_none(), |el| el.opacity(DISABLED));
        div()
            .px(px(S12))
            .pt(px(S8))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(S6))
            .children(
                cli::hooks_note(plan)
                    .map(|said| div().typ(Type::Small).text_color(t.text_muted).child(said)),
            )
            .child(tick)
    }
}

fn tangle_list(tangles: &[Tangle], scroll: &ScrollHandle, t: &Tokens) -> Div {
    let rows = tangles.iter().map(|tangle| {
        div()
            .flex()
            .gap(px(S8))
            .px(px(S8))
            .py(px(S2))
            .child(
                div()
                    .flex_none()
                    .typ(Type::MonoSmall)
                    .text_color(t.text_primary)
                    .child(format!("{}:{}", tangle.path, tangle.line)),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(tangle.authors.join(" and ")),
            )
    });
    scrolled(
        div()
            .id("commits-tangles")
            .size_full()
            .flex()
            .flex_col()
            .p(px(S8))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .child(
                div()
                    .px(px(S8))
                    .pb(px(S6))
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(
                        "Commit these yourself first, or change them so each piece is one author's",
                    ),
            )
            .children(rows),
        scroll,
    )
}

fn scrolled(list: Stateful<Div>, scroll: &ScrollHandle) -> Div {
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .child(super::scroll::elastic("commits-band", scroll, list))
        .vertical_scrollbar(scroll)
}

fn centered(content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .px(px(S16))
        .child(content)
}

// `committing` when the commit step itself failed, which never means there
// was nothing to commit.
fn failed(problem: &Problem, committing: bool) -> Stage {
    let tangles = match problem {
        Problem::Tangled(t) => t.clone(),
        _ => Vec::new(),
    };
    Stage::Failed(
        heading(problem, committing),
        capitalized(&problem.message()),
        tangles,
    )
}

fn heading(problem: &Problem, committing: bool) -> &'static str {
    match problem {
        _ if committing => "Nothing was committed",
        Problem::Clean => "Nothing to commit by session",
        _ => "Can't commit by session here yet",
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn make_label(plan: &Plan) -> String {
    match plan.commits.len() {
        1 => "Make 1 Commit".into(),
        n => format!("Make {n} Commits"),
    }
}

// How many of a list of `total` files show, and how many "more" hides, until
// it is opened: none hidden for a list only a line longer than it shows.
fn cut(total: usize, opened: bool) -> (usize, Option<usize>) {
    if opened || total <= FILES_SHOWN + 1 {
        return (total, None);
    }
    (FILES_SHOWN, Some(total - FILES_SHOWN))
}

// "12 more files", which lists them all. Every file still goes in its commit
// either way; the header's count already says how many.
fn more_files(
    listing: Listing,
    n: usize,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let words = match n {
        1 => "1 more file".to_string(),
        n => format!("{n} more files"),
    };
    let id = match listing {
        Listing::Commit(i) => ElementId::NamedInteger("commit-more".into(), i as u64),
        Listing::LeftOut => ElementId::Name("left-out-more".into()),
    };
    let (hover, lit) = (t.hover, t.text_primary);
    ringed(div().id(id), Role::Button, format!("Show {words}"), t)
        .px(px(S4))
        .mx(px(-S4))
        .rounded(px(R_XS))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .hover(move |s| s.bg(hover).text_color(lit))
        .child(words)
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Overlay::Who(view)) = &mut this.overlay
                && let Some(commits) = &mut view.commits
            {
                commits.opened.insert(listing);
                cx.notify();
            }
        }))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui's own `test` attribute would come with it.
    use super::{FILES_SHOWN, Problem, capitalized, cut, heading};

    // A long list shows its first files and how many more; one only a file
    // longer than that shows them all, as "1 more file" would take a line
    // anyway. Opened, every file shows.
    #[test]
    fn a_long_list_of_files_shows_the_first_and_how_many_more() {
        assert_eq!(cut(3, false), (3, None));
        assert_eq!(cut(FILES_SHOWN + 1, false), (FILES_SHOWN + 1, None));
        assert_eq!(cut(FILES_SHOWN + 2, false), (FILES_SHOWN, Some(2)));
        assert_eq!(cut(5000, false), (FILES_SHOWN, Some(5000 - FILES_SHOWN)));
        assert_eq!(cut(5000, true), (5000, None));
    }

    #[test]
    fn problems_read_as_sentences_on_the_page() {
        assert_eq!(
            capitalized(&Problem::Clean.message()),
            "There are no uncommitted changes"
        );
        assert_eq!(capitalized(""), "");
    }

    #[test]
    fn a_commit_that_failed_never_reads_as_nothing_to_commit() {
        assert_eq!(
            heading(&Problem::Clean, false),
            "Nothing to commit by session"
        );
        assert_eq!(
            heading(&Problem::Staged, false),
            "Can't commit by session here yet"
        );
        for p in [
            Problem::Moved,
            Problem::Locked,
            Problem::Changed("a".into()),
        ] {
            assert_eq!(heading(&p, true), "Nothing was committed");
        }
    }
}
