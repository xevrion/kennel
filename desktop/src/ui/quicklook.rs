// Quick look: an image from a tab's output, as big as the window allows.
// A click on an image path or a pasted "[Image #2]" opens it there, alt+shift+i
// opens the newest image in the tab. Left and right step through every
// image the tab mentions, enter opens a file in your image viewer, esc
// closes. The full size pictures are freed as it closes.
//
// Clicks on files at a line (src/foo.rs:42) come here too and go to your
// editor.

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::launch::{Hold, Launch};
use kennel::provider::Provider;
use kennel::state::TabSpec;
use kennel::text::fit;

use super::controls::{
    Kind, TOOLTIP_DELAY, divider, icon_button, key_button, keycap, modal_surface, tooltip,
};
use super::fx::Presence;
use super::overlay::palette_footer;
use super::settings::Section;
use super::style::px;
use super::style::{H_PANE_HEADER, RISE_DIALOG, S6, S8, S16, S24, S40, Type, TypeExt};
use super::theme::{self, Tokens};
use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::actions::OpenInEditor;
use crate::images::{self, Fit, Loaded, Picture};
use crate::open_file::{self, How};
use crate::platform;
use crate::terminal::{CLICK_WAIT, LinkContext, Quoting, Target, TerminalView, on_own_thread};

pub const LOOK_CONTEXT: &str = "QuickLook";

gpui_kit::actions!(
    quicklook,
    [LookAtImages, CloseLook, PrevImage, NextImage, OpenImage]
);

// The quick look's own height around the picture: header and footer.
const CHROME_H: f32 = H_PANE_HEADER + 36. + 2.;
// The picture's well never gets narrower than this, so the header fits.
const MIN_W: f32 = 420.;
const MIN_H: f32 = 160.;
// Room kept around the surface.
const MARGIN: f32 = S40;
// How much larger than written an SVG may be drawn: a chart fills the
// window, an icon stays an icon.
const VECTOR_GROWTH: f32 = 3.;

// The key that opens it, which closes it again, is in keys.rs.
pub fn bind(cx: &mut App) {
    let look = Some(LOOK_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", CloseLook, look),
        KeyBinding::new("space", CloseLook, look),
        KeyBinding::new("left", PrevImage, look),
        KeyBinding::new("up", PrevImage, look),
        KeyBinding::new("right", NextImage, look),
        KeyBinding::new("down", NextImage, look),
        KeyBinding::new("enter", OpenImage, look),
    ]);
}

pub struct QuickLook {
    links: LinkContext,
    // The images of the tab, in the order its output names them.
    items: Vec<Target>,
    at: usize,
    focus: FocusHandle,
    // Stepped with the workspace's other motion (Workspace::animate).
    presence: Presence,
    // The image a click opened it on; None for alt+shift+i.
    clicked: Option<Target>,
    // The disk saying which of the tab's other images are there (look_at).
    _found: Option<Task<()>>,
    // The read of the transcript that drops pasted images it doesn't have.
    _saved: Option<Task<()>>,
}

// The images to step through and the one shown: `on`, put last if the
// output doesn't name it (or it isn't there any more), or the newest.
fn place(mut items: Vec<Target>, on: Option<Target>) -> Option<(Vec<Target>, usize)> {
    let at = match on {
        Some(on) => match items.iter().position(|t| *t == on) {
            Some(at) => at,
            None => {
                items.push(on);
                items.len() - 1
            }
        },
        None => items.len().checked_sub(1)?,
    };
    Some((items, at))
}

impl QuickLook {
    pub(super) fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    fn current(&self) -> &Target {
        &self.items[self.at]
    }
}

impl Workspace {
    // What paths in a starting tab's output are relative to, and for a
    // claude tab where its pasted images are saved.
    pub(super) fn link_context(&self, index: usize, cwd: &std::path::Path) -> LinkContext {
        let tab = &self.kennel.tabs[index];
        let claude = tab
            .spec
            .session
            .clone()
            .filter(|_| tab.spec.provider == Provider::Claude && tab.spec.agent.is_none())
            .map(|session| {
                let roots = self.kennel.tab_roots(tab);
                // A running tab that was held back has `from` by now. The
                // other tabs' sessions are left out, so that opening or
                // closing one doesn't make every tab's images new ones.
                let hold = Hold {
                    others: Vec::new(),
                    ..self.kennel.hold(tab.id)
                };
                (roots.claude, session, hold)
            });
        LinkContext {
            cwd: cwd.to_path_buf(),
            home: self.kennel.home.clone(),
            claude,
        }
    }

    // A tab's session id can be learned after it started; its pasted images
    // are in that session's transcript.
    pub(super) fn refresh_links(&self, cx: &mut App) {
        for (index, tab) in self.kennel.tabs.iter().enumerate() {
            let Some(view) = tab.view() else {
                continue;
            };
            let cwd = view.read(cx).links().cwd.clone();
            let links = self.link_context(index, &cwd);
            if links.claude != view.read(cx).links().claude {
                view.update(cx, |view, _| view.set_links(links));
            }
        }
    }

    // The terminal reads the editor setting when it says what a click on a
    // file would do.
    pub(super) fn share_editor_setting(&self, cx: &mut App) {
        cx.set_global(open_file::EditorSetting(self.prefs.editor.clone()));
    }

    // A click on something in tab `id`'s output that isn't a URL.
    pub(super) fn open_target(
        &mut self,
        id: u64,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(view) = self.kennel.by_id(id).and_then(|t| t.view()).cloned() else {
            return;
        };
        match target {
            Target::File(place) => {
                let plan = open_file::plan_here(&self.prefs.editor, &place);
                let cwd = view.read(cx).links().cwd.clone();
                match plan.how {
                    // A windowed editor can take a second or two to show;
                    // the toast says the click was heard.
                    How::Window { program, args } => {
                        match open_file::spawn(&program, &args, &cwd) {
                            Ok(()) => {
                                let at = open_file::short_place(&place);
                                self.toast(format!("Opening {at} in {}", plan.name), false, cx);
                            }
                            Err(err) => self.toast(err, true, cx),
                        }
                    }
                    How::Tab { words } => self.edit_in_tab(id, &plan.name, words, window, cx),
                    // Never the file itself: the desktop's default app for
                    // a script or a .desktop file may run it.
                    How::Default => {
                        if let Some(folder) = place.path.parent() {
                            cx.open_with_system(folder);
                        }
                    }
                }
            }
            Target::Image(_) | Target::Pasted(_) => self.look_at(&view, Some(target), window, cx),
            Target::Url(url) => cx.open_url(&url),
        }
    }

    // The key: the open tab's folder in your editor.
    pub(super) fn open_in_editor(
        &mut self,
        _: &OpenInEditor,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.overlay.is_some() {
            return;
        }
        if let Some(id) = self.kennel.tab().map(|t| t.id) {
            self.open_folder_in_editor(id, window, cx);
        }
    }

    // Tab `id`'s folder in the editor a click on a file would open
    // (open_file::folder_plan), from the key, the tab menu or the pane
    // header's button.
    pub(super) fn open_folder_in_editor(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(cwd) = self.kennel.by_id(id).map(|t| t.spec.cwd.clone()) else {
            return;
        };
        if !cwd.is_dir() {
            self.toast(format!("{} isn't there any more", cwd.display()), true, cx);
            return;
        }
        let plan = open_file::folder_plan_here(&self.prefs.editor, &cwd);
        match plan.how {
            How::Window { program, args } => match open_file::spawn(&program, &args, &cwd) {
                Ok(()) => {
                    let folder = cwd
                        .file_name()
                        .map_or_else(|| cwd.display().to_string(), |n| n.to_string_lossy().into());
                    self.toast(format!("Opening {folder} in {}", plan.name), false, cx);
                }
                Err(err) => self.toast(err, true, cx),
            },
            How::Tab { words } => self.edit_in_tab(id, &plan.name, words, window, cx),
            How::Default => self.notice(
                Note::Error,
                "No editor found. Pick one in Settings › Tabs › “Editor”".into(),
                Some(Act::Settings(Section::Tabs)),
                cx,
            ),
        }
    }

    // A file in the file manager, picked out in its folder where the system
    // can do that, else its folder.
    pub(super) fn reveal_file(&mut self, path: &std::path::Path, cx: &mut Context<Workspace>) {
        // The file manager says nothing kennel hears about a file that's
        // gone (open -R fails after it starts), so kennel looks first.
        if !path.exists() {
            self.toast("This file isn't there anymore".into(), true, cx);
            return;
        }
        match platform::files::reveal(path) {
            Some(command) => {
                if let Err(err) = open_file::start(command) {
                    self.toast(format!("Couldn't show the file: {err}"), true, cx);
                }
            }
            None => {
                if let Some(folder) = path.parent() {
                    cx.open_with_system(folder);
                }
            }
        }
    }

    // A terminal editor runs in a new shell tab next to the one the path
    // was in, so it has a terminal of its own and the shell stays after.
    // The file's name came from a link anyone could have printed, so it
    // reaches the editor as an argument where sh can start it
    // (platform::run_then_shell). Only on Windows, or for an editor that
    // only the shell's rc files put on PATH, is it typed in, quoted for the
    // shell the tab runs.
    fn edit_in_tab(
        &mut self,
        from: u64,
        editor: &str,
        words: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(from) else {
            return;
        };
        let (shell, shell_args) = kennel::platform::default_shell();
        let run = kennel::platform::run_then_shell(&shell, &shell_args, &words);
        let line = match &run {
            Some(_) => None,
            None => match command_line(&words, Quoting::of(platform::SYSTEM, &shell)) {
                Some(line) => Some(line),
                None => {
                    self.toast(
                        "That file's name can't be typed into a shell".into(),
                        true,
                        cx,
                    );
                    return;
                }
            },
        };
        let file = words
            .last()
            .and_then(|w| std::path::Path::new(w).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let spec = TabSpec {
            chosen_account: None,
            name: Some(fit(&format!("{editor} {file}"), 40)),
            cwd: tab.spec.cwd.clone(),
            provider: Provider::Shell,
            session: None,
            folder: tab.spec.folder.clone(),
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
        };
        self.next_editor = run;
        let index = self.add(spec, window, cx);
        if let Some(line) = line
            && let Some(view) = self.kennel.tabs.get(index).and_then(|t| t.view())
        {
            view.update(cx, |view, _| {
                view.write_once_started(format!("{line}\r").into_bytes())
            });
        }
    }

    // The editor edit_in_tab left for the shell tab it is starting: sh
    // starts it there, then the shell. Taken either way, so it never
    // reaches another tab. Returns the shell the tab goes on as.
    pub(super) fn take_editor(
        &mut self,
        index: usize,
        fresh: bool,
        launch: &mut Launch,
    ) -> Option<String> {
        let (program, args) = self.next_editor.take()?;
        let spec = &self.kennel.tabs.get(index)?.spec;
        if !fresh || spec.provider != Provider::Shell || spec.agent.is_some() {
            return None;
        }
        launch.args = args;
        Some(std::mem::replace(&mut launch.program, program))
    }

    // alt+shift+i: the newest image in the tab, or closes the quick look.
    pub(super) fn look_at_images(
        &mut self,
        _: &LookAtImages,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.overlay.is_some() {
            return;
        }
        let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() else {
            return;
        };
        self.look_at(&view, None, window, cx);
    }

    // Opens on `target`, or on the newest image when None, with every
    // image of the tab to step through. Which of the images the output
    // names are there is asked of the disk off the UI thread, since a path
    // on a share that went away can hang: a click shows its image at once
    // and the others join it when the disk answers.
    fn look_at(
        &mut self,
        view: &Entity<TerminalView>,
        target: Option<Target>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let (images, links) = {
            let view = view.read(cx);
            (view.images(), view.links().clone())
        };
        let clicked = target.is_some();
        if let Some(target) = target {
            self.show_look(
                links.clone(),
                vec![target.clone()],
                0,
                Some(target),
                window,
                cx,
            );
        }
        let found = cx.spawn(async move |this, cx| {
            let disk = on_own_thread(move || images.look_up());
            let timer = cx.background_executor().timer(CLICK_WAIT);
            let found = futures_lite::future::or(disk, async move {
                timer.await;
                None
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if clicked {
                    this.add_found(found.unwrap_or_default(), cx);
                } else {
                    this.open_found(found, links, cx);
                }
            });
        });
        match &mut self.look {
            Some(look) if clicked => look._found = Some(found),
            _ => found.detach(),
        }
    }

    // The disk answered for a quick look a click opened: the tab's other
    // images join the one clicked.
    fn add_found(&mut self, found: Vec<Target>, cx: &mut Context<Workspace>) {
        let Some(look) = &mut self.look else {
            return;
        };
        let current = look.current().clone();
        if let Some((items, at)) = place(found, Some(current)) {
            look.items = items;
            look.at = at;
        }
        self.keep_saved_pasted(cx);
        cx.notify();
    }

    // The disk answered for alt+shift+i: the quick look opens on the
    // newest image, unless one opened meanwhile.
    fn open_found(
        &mut self,
        found: Option<Vec<Target>>,
        links: LinkContext,
        cx: &mut Context<Workspace>,
    ) {
        if self.look.is_some() || self.overlay.is_some() {
            return;
        }
        let Some(found) = found else {
            self.toast(
                "The disk didn't answer for this tab's images".into(),
                true,
                cx,
            );
            return;
        };
        let Some((items, at)) = place(found, None) else {
            self.toast("No images in this tab's output yet".into(), false, cx);
            return;
        };
        self.if_shown(cx, move |this, window, cx| {
            this.show_look(links, items, at, None, window, cx);
            this.keep_saved_pasted(cx);
        });
    }

    fn show_look(
        &mut self,
        links: LinkContext,
        items: Vec<Target>,
        at: usize,
        clicked: Option<Target>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let mut presence = Presence::new(RISE_DIALOG, 0.);
        presence.show(self.calm(cx));
        let look = QuickLook {
            links,
            items,
            at,
            focus: cx.focus_handle(),
            presence,
            clicked,
            _found: None,
            _saved: None,
        };
        window.focus(&look.focus, cx);
        // One fading out goes at once, as a dialog's does for the next.
        self.look_leaving = None;
        self.look = Some(look);
        self.load_look(cx);
        cx.notify();
    }

    // "[Image #9]" in the output with no image 9 in the transcript (not
    // sent yet, or only quoted) is left out of the steps once a read of the
    // transcript in the background says so. The one you clicked stays;
    // alt+shift+i moves on to the newest image that is there.
    fn keep_saved_pasted(&mut self, cx: &mut Context<Workspace>) {
        let Some(look) = &mut self.look else {
            return;
        };
        let Some((claude, session, hold)) = look.links.claude.clone() else {
            return;
        };
        if !look.items.iter().any(|t| matches!(t, Target::Pasted(_))) {
            return;
        }
        look._saved = Some(cx.spawn(async move |this, cx| {
            let saved = cx
                .background_spawn(async move { images::pasted_numbers(&claude, &session, &hold) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(look) = &mut this.look else {
                    return;
                };
                let current = look.current().clone();
                let clicked = look.clicked.clone();
                look.items.retain(|t| match t {
                    Target::Pasted(n) => saved.contains(n) || Some(t) == clicked.as_ref(),
                    _ => true,
                });
                if look.items.is_empty() {
                    this.let_look_go(cx);
                    this.toast("No images in this tab's output yet".into(), false, cx);
                    this.if_shown(cx, |this, window, cx| this.focus_active(window, cx));
                    return;
                }
                let newest = look.items.len() - 1;
                look.at = look
                    .items
                    .iter()
                    .position(|t| *t == current)
                    .unwrap_or(newest);
                this.load_look(cx);
                cx.notify();
            });
        }));
    }

    fn load_look(&mut self, cx: &mut Context<Workspace>) {
        let Some(look) = &self.look else {
            return;
        };
        let Some(source) = look.links.source(look.current()) else {
            return;
        };
        // A pasted image that wasn't saved before may be by now.
        images::forget_failures(cx);
        let this = cx.weak_entity();
        images::load(source, Fit::Full, cx, move |cx| {
            let _ = this.update(cx, |_, cx| cx.notify());
        });
    }

    pub(super) fn close_look(
        &mut self,
        _: &CloseLook,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.look.is_some() {
            self.let_look_go(cx);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    // Closes the quick look the way dialogs close: it fades out, with no
    // keys or clicks, and its full size image goes once it is gone.
    fn let_look_go(&mut self, cx: &mut Context<Workspace>) {
        let Some(mut look) = self.look.take() else {
            return;
        };
        look.presence.hide(self.calm(cx));
        if look.presence.visible() {
            self.look_leaving = Some(look);
        } else {
            images::release_full(cx);
        }
    }

    // On the shared clock, so KENNEL_SLOW slows it and a slow frame moves
    // it as far as everything else.
    pub(super) fn tick_look(&mut self, dt: f32) {
        for look in [&mut self.look, &mut self.look_leaving]
            .into_iter()
            .flatten()
        {
            look.presence.step(dt);
        }
    }

    pub(super) fn look_moving(&self) -> bool {
        [&self.look, &self.look_leaving]
            .into_iter()
            .flatten()
            .any(|look| look.presence.moving())
    }

    fn step_look(&mut self, by: isize, cx: &mut Context<Workspace>) {
        let Some(look) = &mut self.look else {
            return;
        };
        let n = look.items.len() as isize;
        look.at = (look.at as isize + by).rem_euclid(n) as usize;
        self.load_look(cx);
        cx.notify();
    }

    fn open_in_viewer(&mut self, cx: &mut Context<Workspace>) {
        if let Some(Target::Image(path)) = self.look.as_ref().map(|l| l.current()) {
            cx.open_with_system(path);
        }
    }

    pub(super) fn render_quicklook(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        if self
            .look_leaving
            .as_ref()
            .is_some_and(|look| !look.presence.visible())
        {
            self.look_leaving = None;
            // A quick look opened meanwhile keeps its image.
            if self.look.is_none() {
                images::release_full(cx);
            }
        }
        let (look, live) = match (&self.look, &self.look_leaving) {
            (Some(look), _) => (look, true),
            (None, Some(look)) => (look, false),
            (None, None) => return None,
        };
        let t = theme::tokens(cx).clone();
        let target = look.current().clone();
        let source = look.links.source(&target);
        let (count, at, presence) = (look.items.len(), look.at, look.presence);
        let focus = look.focus.clone();
        // The full picture, or its thumbnail scaled up while that decodes.
        let full = source.as_ref().and_then(|s| images::get(s, Fit::Full, cx));
        let shown = match full {
            Some(loaded) => Some(loaded),
            None => source
                .as_ref()
                .and_then(|s| images::get(s, Fit::Thumb, cx))
                .filter(|l| l.is_ok()),
        };
        let viewport = window.viewport_size();
        let room = size(
            (viewport.width - px(2. * MARGIN)).max(px(MIN_W)),
            (viewport.height - px(2. * MARGIN + CHROME_H)).max(px(MIN_H)),
        );
        let body = picture(shown.as_ref(), room, &t);
        let name = match &target {
            Target::Image(path) => path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            Target::Pasted(n) => format!("Image #{n}"),
            _ => String::new(),
        };
        let dims = match &shown {
            Some(Ok(p)) if p.no_text => format!("{} × {}, no text", p.width, p.height),
            Some(Ok(p)) => format!("{} × {}", p.width, p.height),
            _ => String::new(),
        };
        let is_file = matches!(target, Target::Image(_));
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(H_PANE_HEADER))
            .pl(px(S16))
            .pr(px(S6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(px(S8))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::BodyStrong)
                            .text_color(t.text_primary)
                            .child(name),
                    )
                    .when(!is_file, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .typ(Type::Small)
                                .text_color(t.text_muted)
                                .child("Pasted"),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .typ(Type::MonoSmall)
                            .text_color(t.text_muted)
                            .child(dims),
                    ),
            )
            .when(is_file, |el| {
                el.child(
                    key_button("look-open", "Open in viewer", "enter", Kind::Ghost, &t)
                        .when(live, |el| {
                            el.on_click(cx.listener(|this, _, _, cx| this.open_in_viewer(cx)))
                        }),
                )
            })
            .child(
                icon_button("look-close", IconName::Close.path(), "Close", &t).when(live, |el| {
                    el.tooltip(tooltip("Close", Some("esc")))
                        .tooltip_show_delay(TOOLTIP_DELAY)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_look(&CloseLook, window, cx)
                        }))
                }),
            );
        // Stepping is only offered when there is somewhere to step to.
        let step = (count > 1).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S6))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(keycap("left", &t))
                .child(keycap("right", &t))
                .child("Step")
                .into_any_element()
        });
        let hints = step
            .into_iter()
            .chain([super::controls::hint("esc", "Close", &t).into_any_element()]);
        let footer = palette_footer(format!("{} of {count}", at + 1), hints, &t);
        let surface = modal_surface(&t)
            .id("quicklook")
            .flex_none()
            .min_w(px(MIN_W))
            .max_w(viewport.width - px(2. * MARGIN))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(divider(false, &t))
            .child(body)
            .child(footer);
        if presence.moving() {
            window.request_animation_frame();
        }
        let scrim = div()
            .id("quicklook-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.bg_scrim)
            .when(presence.moving(), |el| el.opacity(presence.opacity()))
            .child(div().mt(px(presence.offset())).child(surface));
        // On its way out it takes no keys and no clicks, which go to what
        // is under it.
        if !live {
            return Some(scrim.into_any_element());
        }
        Some(
            scrim
                .key_context(LOOK_CONTEXT)
                .track_focus(&focus)
                .occlude()
                .on_action(cx.listener(Self::close_look))
                .on_action(cx.listener(|this, _: &PrevImage, _, cx| this.step_look(-1, cx)))
                .on_action(cx.listener(|this, _: &NextImage, _, cx| this.step_look(1, cx)))
                .on_action(cx.listener(|this, _: &OpenImage, _, cx| this.open_in_viewer(cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_look(&CloseLook, window, cx)),
                )
                .into_any_element(),
        )
    }
}

// The picture fit into `room`, on an inset well that shows through where it
// is transparent. A pixel image never goes past its own size; an SVG may
// grow up to VECTOR_GROWTH times.
fn picture(shown: Option<&Loaded>, room: Size<Pixels>, t: &Tokens) -> AnyElement {
    let well = |w: Pixels, h: Pixels| {
        div()
            .flex()
            .items_center()
            .justify_center()
            .w(w.max(px(MIN_W)))
            .h(h.max(px(MIN_H)))
            .bg(t.bg_inset)
    };
    match shown {
        Some(Ok(Picture {
            image,
            width,
            height,
            vector,
            ..
        })) => {
            let (w, h) = (px(*width as f32), px(*height as f32));
            let most = if *vector { VECTOR_GROWTH } else { 1. };
            let scale = (room.width / w).min(room.height / h).min(most);
            well(w * scale, h * scale)
                .child(img(image.clone()).w(w * scale).h(h * scale))
                .into_any_element()
        }
        Some(Err(err)) => well(px(MIN_W), px(MIN_H))
            .px(px(S24))
            .typ(Type::Small)
            .text_color(t.text_muted)
            .child(err.clone())
            .into_any_element(),
        None => well(px(MIN_W), px(MIN_H))
            .typ(Type::Small)
            .text_color(t.text_muted)
            .child("Loading")
            .into_any_element(),
    }
}

// The editor's words as one line the shell runs as typed: each quoted the
// way that shell reads quotes, when it has to be. None when a word holds
// what its quoting can't (see Quoting::quote).
fn command_line(words: &[String], quoting: Quoting) -> Option<String> {
    let quoted: Option<Vec<String>> = words
        .iter()
        .map(|w| quoting.quote(std::path::Path::new(w)))
        .collect();
    quoted.map(|q| q.join(" "))
}

#[cfg(test)]
mod tests {
    use super::super::headless::Headless;
    use super::{LinkContext, Quoting, Target, command_line};

    fn open(h: &mut Headless) {
        h.window.update(|this, window, cx| {
            let links = LinkContext {
                cwd: "/".into(),
                home: "/".into(),
                claude: None,
            };
            let items = vec![Target::Image("/no/such.png".into())];
            this.show_look(links, items, 0, None, window, cx);
        });
        h.window.draw();
    }

    fn close(h: &mut Headless) {
        h.window
            .update(|this, window, cx| this.close_look(&super::CloseLook, window, cx));
        h.window.draw();
    }

    // Closed, it fades out as dialogs do, open to nothing; with reduced
    // motion it goes at once. A new one drops one still fading.
    #[test]
    fn quick_look_fades_out_without_the_keys() {
        let mut h = Headless::new();
        open(&mut h);
        close(&mut h);
        assert!(h.read(|this, _, _| this.look.is_none() && this.look_leaving.is_some()));
        open(&mut h);
        assert!(h.read(|this, _, _| this.look.is_some() && this.look_leaving.is_none()));
        h.window.update(|_, _, cx| cx.set_reduce_motion(true));
        close(&mut h);
        assert!(h.read(|this, _, _| this.look.is_none() && this.look_leaving.is_none()));
    }

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn editor_commands_are_typed_safely() {
        let posix = Quoting::Posix;
        assert_eq!(
            command_line(
                &words(&["nvim", "+call cursor(42,7)", "/w/my file.rs"]),
                posix
            )
            .unwrap(),
            "nvim '+call cursor(42,7)' '/w/my file.rs'"
        );
        assert_eq!(
            command_line(&words(&["hx", "/w/src/x.rs:3:1"]), posix).unwrap(),
            "hx /w/src/x.rs:3:1"
        );
        for quoting in [Quoting::Posix, Quoting::PowerShell, Quoting::Cmd] {
            assert_eq!(
                command_line(&words(&["nvim", "/w/a\nrm -rf ~"]), quoting),
                None
            );
        }
    }

    // Names made to close the quotes early in PowerShell, which takes a
    // curly quote for one, and in cmd.
    #[test]
    fn a_windows_shell_gets_an_editor_line_quoted_its_own_way() {
        let line = |name, quoting| command_line(&words(&["nvim", name]), quoting);
        assert_eq!(
            line(r"C:\r\x’;calc;’.rs", Quoting::PowerShell).unwrap(),
            r"nvim 'C:\r\x’’;calc;’’.rs'"
        );
        assert_eq!(
            line(r"C:\r\a&calc.rs", Quoting::Cmd).unwrap(),
            r#"nvim "C:\r\a&calc.rs""#
        );
        assert_eq!(line("C:\\r\\a\"&calc&\".rs", Quoting::Cmd), None);
        assert_eq!(
            line(r"C:\r\it's.rs", Quoting::Nu).unwrap(),
            r"nvim r#'C:\r\it's.rs'#"
        );
    }
}
