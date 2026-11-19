use std::path::{Path, PathBuf};

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::folders::Place;
use kennel::launch;
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::sets::{self, Set};
use kennel::text::fit;

use super::controls::{Kind, bare_input, input_frame, key_button};
use super::forms::{dialog_body, dialog_footer, field_error};
use super::new_tab::SetOffer;
use super::settings::Section;
use super::style::px;
use super::style::{H_INPUT_INNER, S20, Type};
use super::theme::{self, mono};
use super::workspace::{Overlay, Workspace};
use crate::app::Confirm;
use crate::queue;

// Project sets (kennel::sets): a folder's tabs saved under a name from the
// folder's menu, and opened again from the new tab dialog's list in any
// folder, each tab with a new session. This holds the dialog that asks for
// the name, and opening a set's tabs.

// What the name dialog names: a folder's tabs as a new set, or a set
// renamed from the settings, which it goes back to.
// The same dialog names workspaces (workspaces.rs): a new one, which the
// tabs or the folder it was made for move to, or one renamed, by its id.
pub enum Naming {
    Save {
        folder: String,
    },
    Rename {
        old: String,
    },
    NewSpace {
        tabs: Vec<u64>,
        folder: Option<String>,
    },
    RenameSpace {
        id: String,
    },
}

pub struct SetForm {
    pub naming: Naming,
    pub input: Entity<InputState>,
    error: Option<String>,
}

impl SetForm {
    pub(super) fn named(
        naming: Naming,
        name: String,
        window: &mut Window,
        cx: &mut App,
    ) -> SetForm {
        SetForm::new(naming, name, window, cx)
    }

    fn new(naming: Naming, name: String, window: &mut Window, cx: &mut App) -> SetForm {
        let placeholder = match naming {
            Naming::Save { .. } | Naming::Rename { .. } => "api and tests",
            Naming::NewSpace { .. } | Naming::RenameSpace { .. } => "Client work",
        };
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(name)
        });
        input.update(cx, |input, cx| input.select_all(window, cx));
        SetForm {
            naming,
            input,
            error: None,
        }
    }

    pub fn opened_in_settings(&self) -> bool {
        matches!(self.naming, Naming::Rename { .. })
    }

    #[cfg(debug_assertions)]
    pub fn set(&self, text: &str, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
    }
}

// "1 tab", "3 tabs", for a set's row.
pub(super) fn tab_count(set: &Set) -> String {
    match set.tabs.len() {
        1 => "1 tab".into(),
        n => format!("{n} tabs"),
    }
}

impl Workspace {
    // The sets the new tab dialog lists, read again so a hand edit of
    // sets.json shows.
    pub(super) fn set_offers(&mut self, cx: &mut Context<Workspace>) -> Vec<SetOffer> {
        if let Some(warning) = self.kennel.reload_sets() {
            self.toast(warning, true, cx);
        }
        let home = self.kennel.home.clone();
        self.kennel
            .sets
            .iter()
            .filter(|set| !set.tabs.is_empty())
            .map(|set| SetOffer {
                name: set.name.clone(),
                tabs: tab_count(set),
                root: saved_root(set, &home),
                worktree: set.worktree,
            })
            .collect()
    }

    // "Save tabs as a set…" from a folder's menu: asks only for the name,
    // which starts as the folder's.
    pub(super) fn open_save_set(
        &mut self,
        folder: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(name) = self.kennel.folder(&folder).map(|f| f.name.clone()) else {
            return;
        };
        let form = SetForm::new(Naming::Save { folder }, name, window, cx);
        self.open_overlay(Overlay::SetName(form), window, cx);
    }

    pub(super) fn open_rename_set(
        &mut self,
        old: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let form = SetForm::new(Naming::Rename { old: old.clone() }, old, window, cx);
        self.open_overlay(Overlay::SetName(form), window, cx);
    }

    pub(super) fn submit_set_form(
        &mut self,
        mut form: SetForm,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let text = form.input.read(cx).value().to_string();
        // A workspace's name: an empty one says why, a rename changes it
        // where it stands.
        if let Naming::NewSpace { .. } | Naming::RenameSpace { .. } = &form.naming {
            if text.trim().is_empty() {
                form.error = Some("A workspace needs a name".into());
                self.overlay = Some(Overlay::SetName(form));
                cx.notify();
                return;
            }
            let naming = std::mem::replace(&mut form.naming, Naming::Rename { old: String::new() });
            self.overlay = Some(Overlay::SetName(form));
            self.close_overlay(window, cx);
            let said = match naming {
                Naming::NewSpace { tabs, folder } => {
                    self.make_workspace(&text, &tabs, folder.as_deref(), window, cx)
                }
                Naming::RenameSpace { id } => {
                    let at = self.kennel.spaces.iter().position(|s| s.id == id);
                    if let Some(at) = at {
                        self.kennel.rename_workspace(at, &text);
                        self.save(cx);
                    }
                    format!("Renamed the workspace {}", fit(text.trim(), 24))
                }
                Naming::Save { .. } | Naming::Rename { .. } => String::new(),
            };
            // Nothing to say yet while a move asks first (make_workspace).
            if !said.is_empty() {
                self.done(said, cx);
            }
            return;
        }
        // A set renamed from the settings: its rename button there is
        // named after it, so the keys look for the new name.
        let mut renamed = None;
        let done = match &form.naming {
            Naming::Save { folder } => self.kennel.save_set(folder, &text).map(|name| {
                let n = sets::find(&self.kennel.sets, &name).map_or(0, |s| s.tabs.len());
                let tabs = if n == 1 { "its tab" } else { "its tabs" };
                format!(
                    "Saved {} as a set. The new tab dialog opens {tabs} again in any folder",
                    fit(&name, 24)
                )
            }),
            Naming::Rename { old } => self.kennel.rename_set(old, &text).map(|name| {
                let said = format!("Renamed the set {}", fit(&name, 24));
                renamed = Some(name);
                said
            }),
            Naming::NewSpace { .. } | Naming::RenameSpace { .. } => return,
        };
        match done {
            Ok(message) => {
                let back = form.opened_in_settings();
                // Back in its place, so it fades out like any dialog, or
                // the settings take over its scrim.
                self.overlay = Some(Overlay::SetName(form));
                if back {
                    self.open_settings_at(Section::Tabs, window, cx);
                    if let Some(name) = renamed {
                        self.return_to_control(format!("Rename {name}"));
                    }
                } else {
                    self.close_overlay(window, cx);
                }
                self.done(message, cx);
            }
            Err(err) => {
                form.error = Some(err);
                self.overlay = Some(Overlay::SetName(form));
                cx.notify();
            }
        }
    }

    // "Delete set…", from a folder's menu or the settings, after a question.
    pub(super) fn ask_delete_set(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.confirm(Confirm::DeleteSet(name), window, cx);
    }

    pub(super) fn delete_set(&mut self, name: &str, cx: &mut Context<Workspace>) {
        match self.kennel.delete_set(name) {
            Ok(()) => self.done(format!("Deleted the set {}", fit(name, 24)), cx),
            Err(err) => self.toast(err, true, cx),
        }
        cx.notify();
    }

    // The set's tabs under `base`, in a new folder named after it, each
    // started at once on a new session. A claude or codex tab's task is its
    // first prompt, as "Start a tab with a task" gives it (task.rs); any
    // other tab's is typed in once it is up and never entered. The first of
    // the tabs is the one shown.
    pub(super) fn open_set(
        &mut self,
        name: &str,
        base: PathBuf,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(set) = sets::find(&self.kennel.sets, name).cloned() else {
            self.toast(format!("There is no set named {name} any more"), true, cx);
            return;
        };
        let opened = match self.kennel.open_set(&set, &base) {
            Ok(opened) => opened,
            Err(err) => {
                self.toast(err, true, cx);
                return;
            }
        };
        self.save(cx);
        for (id, task) in &opened {
            let Some(index) = self.kennel.index_of(*id) else {
                continue;
            };
            let agent_task = launch::takes_task(&self.kennel.tabs[index].spec);
            self.next_task = task.clone().filter(|_| agent_task);
            self.start(index, true, window, cx);
            let line = task
                .as_deref()
                .filter(|_| !agent_task)
                .and_then(queue::typed_line);
            if let (Some(line), Some(view)) = (line, self.kennel.by_id(*id).and_then(|t| t.view()))
            {
                view.update(cx, |view, _| view.write_once_started(line));
            }
        }
        if let Some(index) = opened.first().and_then(|(id, _)| self.kennel.index_of(*id)) {
            self.show(index, window, cx);
        }
        self.read_branches(cx);
        let at = tilde(&base, &self.kennel.home);
        self.done(format!("Opened {} in {at}", fit(&set.name, 24)), cx);
    }

    // Opens a set in a new worktree of `dir` on `branch`, which git makes
    // off the UI thread; the new tab dialog stays open while it does, and
    // shows git's refusal under the branch field.
    pub(super) fn open_set_in(
        &mut self,
        name: String,
        dir: PathBuf,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let opened = self.opened;
        cx.spawn_in(window, async move |this, cx| {
            let wanted = branch.clone();
            let made = cx
                .background_spawn(async move { sets::worktree(&dir, &wanted) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.set_worktree_made(opened, &name, made, branch, window, cx);
            });
        })
        .detach();
    }

    fn set_worktree_made(
        &mut self,
        opened: u64,
        name: &str,
        made: Result<PathBuf, String>,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let waiting = self.opened == opened && matches!(self.overlay, Some(Overlay::NewTab(_)));
        match (made, waiting) {
            (Ok(dir), true) => {
                let dialog = self.overlay.take();
                self.open_set(name, dir, window, cx);
                if let Some(dialog) = dialog {
                    self.leave(dialog, cx);
                }
            }
            // The dialog was closed meanwhile: the worktree is there, and
            // nothing opens in it unasked.
            (Ok(dir), false) => {
                let at = tilde(&dir, &self.kennel.home);
                self.done(format!("Made worktree {at}"), cx);
            }
            (Err(message), true) => {
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
                    dialog.refuse(branch, message);
                }
                cx.notify();
            }
            (Err(message), false) => self.toast(message, true, cx),
        }
    }

    pub(super) fn render_set_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::SetName(form)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let (title, description, yes, no) = match &form.naming {
            Naming::Save { folder } => {
                let n = self.kennel.in_folder(folder).count();
                let tabs = if n == 1 {
                    "Its tab".to_string()
                } else {
                    format!("Its {n} tabs")
                };
                // A folder on another account says which, since the set
                // opens on it anywhere.
                let account = [Provider::Claude, Provider::Codex]
                    .into_iter()
                    .find_map(|p| self.kennel.account_label(Place::at(Some(folder)), p))
                    .filter(|l| !l.own)
                    .map_or(String::new(), |l| format!(", on the {} account", l.name));
                (
                    "Save tabs as a set".to_string(),
                    format!(
                        "{tabs}, with their names, notes and brakes and the environment \
                         they start with{account}. The new tab dialog opens them again in \
                         any folder, each with a new session."
                    ),
                    "Save set",
                    "Cancel",
                )
            }
            Naming::Rename { old } => (
                format!("Rename {}", fit(old, 30)),
                "Folders it opened keep their names.".to_string(),
                "Rename",
                "Back",
            ),
            Naming::NewSpace { tabs, folder } => {
                let moving = match (tabs.len(), folder) {
                    (_, Some(_)) => "The folder and its tabs move there, and keep running.",
                    (0, None) => "It starts empty, with its own folders, tabs and panes.",
                    (1, None) => "The tab moves there and keeps running.",
                    (_, None) => "The tabs move there and keep running.",
                };
                (
                    "New workspace".to_string(),
                    moving.to_string(),
                    "Make workspace",
                    "Cancel",
                )
            }
            Naming::RenameSpace { id } => {
                let old = (self.kennel.spaces.iter().find(|s| s.id == *id))
                    .map_or(String::new(), |s| s.name.clone());
                (
                    format!("Rename {}", fit(&old, 30)),
                    "Its folders and tabs stay as they are.".to_string(),
                    "Rename",
                    "Cancel",
                )
            }
        };
        let focused = form.input.focus_handle(cx).is_focused(window);
        let failed = form.error.is_some();
        let field = input_frame(&t, focused && !failed)
            .when(failed, |el| el.border_color(t.danger))
            .font_family(mono())
            .child(bare_input(
                &form.input,
                "Set name",
                Type::Body,
                H_INPUT_INNER,
            ));
        dialog_body(title, None, &t)
            .child(super::forms::prose(
                &description,
                super::style::Type::Small,
                t.text_secondary,
                &t,
            ))
            .child(div().mt(px(S20)).child(field))
            .children(form.error.clone().map(|err| field_error(err, &t)))
            .child(
                dialog_footer()
                    .child(
                        key_button("set-cancel", no, "esc", Kind::Ghost, &t).on_click(
                            cx.listener(|this, _, window, cx| this.cancel_set_form(window, cx)),
                        ),
                    )
                    .child(
                        key_button("set-save", yes, "enter", Kind::Primary, &t).on_click(
                            cx.listener(|this, _, window, cx| {
                                if let Some(Overlay::SetName(form)) = this.overlay.take() {
                                    this.submit_set_form(form, window, cx);
                                }
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    // Esc: renaming from the settings goes back to them.
    pub(super) fn cancel_set_form(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        match &self.overlay {
            Some(Overlay::SetName(form)) if form.opened_in_settings() => {
                self.open_settings_at(Section::Tabs, window, cx)
            }
            _ => self.close_overlay(window, cx),
        }
    }
}

// The folder a picked set offers to open in: the one it was saved from,
// while that is still there.
pub(super) fn saved_root(set: &Set, home: &Path) -> Option<String> {
    sets::root_dir(set, home)
        .filter(|dir| dir.is_dir())
        .map(|dir| tilde(&dir, home))
}
