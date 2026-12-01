// The settings page's keys: every action in keys.rs with the keys it has
// now. A click on one, or enter on it, waits for the next key pressed, which
// becomes its key, and esc gives up. A key another action has says which,
// and one that would get in a tab's way says how; enter then swaps the two,
// or uses it anyway. Each change is saved to keys.json at once
// (keys::save), so the key sheet, keycaps and tooltips show it everywhere.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{
    Kind, Named, Size, Tone, badge, button_ring, button_with, icon_button, keycap, lift, tooltip,
    tooltip_delay,
};
use super::forms::prose;
use super::style::px;
use super::style::{H_ICON_BUTTON, R_XS, S2, S4, S6, S8, S12, Type, TypeExt};
use super::theme::Tokens;
use super::workspace::{Overlay, Workspace};
use crate::keymap_file;
use crate::keys::{self, ENTRIES, Key, MODIFIER_TAPS};
use crate::platform::SYSTEM;

// Back to kennel's own: one of gpui-kit's default icons, which are the only
// ones it carries.
const RESET_ICON: &str = "icons/undo-2.svg";

// A line the arrow keys can be on: the reset button over the list, or an
// action, by its place in ENTRIES.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyLine {
    ResetAll,
    Action(usize),
}

// What a change said, under the line it was made on.
struct Note {
    line: KeyLine,
    text: String,
    error: bool,
}

pub struct KeyChanger {
    // The line the arrow keys are on while the list has them, else None.
    pub cursor: Option<KeyLine>,
    // The action waiting for its new key.
    recording: Option<usize>,
    // A key pressed for it that another action has, until enter swaps or
    // esc gives up.
    taken: Option<Key>,
    note: Option<Note>,
    // Reset all was asked once; a second press does it.
    confirm_all: bool,
    // The lines as last drawn, with the place of each among the page's
    // rows, for the arrow keys and for scrolling one into sight.
    pub drawn: Vec<(KeyLine, usize)>,
    _intercept: Subscription,
}

impl KeyChanger {
    pub fn new(cx: &mut Context<Workspace>) -> KeyChanger {
        // Ahead of every key binding, so the key being recorded doesn't also
        // do what it does now, and every key can be recorded.
        let workspace = cx.weak_entity();
        let intercept = cx.intercept_keystrokes(move |event, _, cx| {
            let _ = workspace.update(cx, |this, cx| this.key_pressed(&event.keystroke, cx));
        });
        KeyChanger {
            cursor: None,
            recording: None,
            taken: None,
            note: None,
            confirm_all: false,
            drawn: Vec::new(),
            _intercept: intercept,
        }
    }

    fn stop(&mut self) {
        self.recording = None;
        self.taken = None;
    }

    // The list lets go of the keys: tab, or a click elsewhere.
    pub fn leave(&mut self) {
        self.stop();
        self.cursor = None;
        self.confirm_all = false;
    }

    // Tab onto the list: its first action, or what was last chosen.
    pub fn enter(&mut self) -> bool {
        let first = self
            .drawn
            .iter()
            .map(|(line, _)| *line)
            .find(|line| matches!(line, KeyLine::Action(_)));
        let kept = self
            .cursor
            .filter(|at| self.drawn.iter().any(|(line, _)| line == at));
        self.cursor = kept.or(first);
        self.cursor.is_some()
    }

    // The page's row the cursor is on, to scroll into sight.
    pub fn cursor_row(&self) -> Option<usize> {
        let at = self.cursor?;
        self.drawn
            .iter()
            .find(|(line, _)| *line == at)
            .map(|(_, row)| *row)
    }

    fn step(&mut self, step: isize) {
        let lines: Vec<KeyLine> = self.drawn.iter().map(|(line, _)| *line).collect();
        let Some(last) = lines.len().checked_sub(1) else {
            return;
        };
        let at = self
            .cursor
            .and_then(|at| lines.iter().position(|line| *line == at));
        let next = match at {
            Some(at) => (at as isize + step).clamp(0, last as isize) as usize,
            None => 0,
        };
        self.cursor = Some(lines[next]);
        self.confirm_all = false;
    }

    fn note(&mut self, line: KeyLine, text: String, error: bool) {
        self.note = Some(Note { line, text, error });
    }

    fn note_on(&self, line: KeyLine) -> Option<&Note> {
        self.note.as_ref().filter(|n| n.line == line)
    }
}

// Whether any action has keys other than kennel's own.
fn any_changed() -> bool {
    keys::now() != keys::default_keys(SYSTEM)
}

fn labels(keys: &[Key]) -> Vec<String> {
    keys.iter().map(|k| k.label(SYSTEM)).collect()
}

// The actions the settings filter leaves: every one when `whole` (no filter,
// or one about keys in general), else those whose name, id or keys hold it.
pub fn shown_actions(query: &str, whole: bool) -> Vec<usize> {
    let now = keys::now();
    (0..ENTRIES.len())
        .filter(|&i| {
            whole
                || ENTRIES[i].name.to_lowercase().contains(query)
                || ENTRIES[i].id.contains(query)
                || labels(&now[i]).iter().any(|label| {
                    label.to_lowercase().contains(query)
                        || keys::label_words(label).iter().any(|w| *w == query)
                })
        })
        .collect()
}

// The lines the arrow keys walk, in the order they are drawn: reset all
// while there is something to reset, then the actions.
pub fn lines(actions: &[usize]) -> Vec<KeyLine> {
    let reset = (any_changed() && !actions.is_empty()).then_some(KeyLine::ResetAll);
    reset
        .into_iter()
        .chain(actions.iter().map(|&i| KeyLine::Action(i)))
        .collect()
}

// What a change did to the other actions, in words.
fn others_changed(before: &[Vec<Key>], after: &[Vec<Key>], except: usize) -> Vec<String> {
    (0..ENTRIES.len())
        .filter(|&i| i != except && before[i] != after[i])
        .map(|i| {
            let name = ENTRIES[i].name;
            if after[i].is_empty() {
                format!("“{name}” has no key now")
            } else {
                format!("“{name}” has {} now", labels(&after[i]).join(", "))
            }
        })
        .collect()
}

impl Workspace {
    fn key_changer(&mut self) -> Option<&mut KeyChanger> {
        match &mut self.overlay {
            Some(Overlay::Settings(page)) => Some(&mut page.keys),
            _ => None,
        }
    }

    // Every key while an action waits for its new one.
    pub(super) fn key_pressed(&mut self, keystroke: &Keystroke, cx: &mut Context<Workspace>) {
        let Some(changer) = self.key_changer() else {
            return;
        };
        let Some(at) = changer.recording else {
            return;
        };
        cx.stop_propagation();
        let name = keystroke.key.as_str();
        if MODIFIER_TAPS.contains(&name) {
            return;
        }
        let mods = keystroke.modifiers;
        let plain = !mods.modified();
        if plain && name == "escape" {
            changer.stop();
            cx.notify();
            return;
        }
        if plain
            && name == "enter"
            && let Some(key) = changer.taken.take()
        {
            return self.give_key(at, &key, true, cx);
        }
        match Key::pressed(
            mods.control,
            mods.alt,
            mods.shift,
            mods.platform,
            name,
            SYSTEM,
        ) {
            Some(key) => self.offer_key(at, key, cx),
            None => {
                changer.taken = None;
                let text = format!("Kennel can't use {name}. Try another key.");
                changer.note(KeyLine::Action(at), text, true);
                cx.notify();
            }
        }
    }

    // A key pressed for action `at`: refused with why, given at once when it
    // is free and fine, or held while another action has it or it comes
    // with a warning (ctrl+c stops the program in a tab), until enter says
    // to use it anyway.
    pub(super) fn offer_key(&mut self, at: usize, key: Key, cx: &mut Context<Workspace>) {
        let entry = &ENTRIES[at];
        let now = keys::now();
        let Some(changer) = self.key_changer() else {
            return;
        };
        changer.taken = None;
        let warning = match keymap_file::check(&key, entry.id, entry, SYSTEM) {
            Ok(warning) => warning,
            Err(why) => {
                changer.note(KeyLine::Action(at), why, true);
                cx.notify();
                return;
            }
        };
        if now[at] == [key.clone()] {
            changer.stop();
            changer.note = None;
            cx.notify();
            return;
        }
        if warning.is_none() && keys::owners(&now, at, &key).is_empty() {
            self.give_key(at, &key, false, cx);
        } else {
            changer.taken = Some(key);
            changer.note = None;
            cx.notify();
        }
    }

    // Enter, or its button over the list, on a key held back.
    pub(super) fn swap_taken(&mut self, cx: &mut Context<Workspace>) {
        let Some(changer) = self.key_changer() else {
            return;
        };
        if let (Some(at), Some(key)) = (changer.recording, changer.taken.take()) {
            self.give_key(at, &key, true, cx);
        }
    }

    fn give_key(&mut self, at: usize, key: &Key, swap: bool, cx: &mut Context<Workspace>) {
        let before = keys::now();
        let after = keys::given(&before, at, key, swap, SYSTEM);
        let said = sentences(others_changed(&before, &after, at));
        self.save_keys(after, KeyLine::Action(at), said, cx);
    }

    pub(super) fn reset_key(&mut self, at: usize, cx: &mut Context<Workspace>) {
        let before = keys::now();
        if before[at] == keys::default_keys(SYSTEM)[at] {
            return;
        }
        let after = keys::reset(&before, at, SYSTEM);
        let mut said = vec!["Back to Kennel's own".to_string()];
        said.extend(others_changed(&before, &after, at));
        self.save_keys(after, KeyLine::Action(at), sentences(said), cx);
    }

    // The first press asks, the second resets every key.
    fn reset_all(&mut self, cx: &mut Context<Workspace>) {
        let Some(changer) = self.key_changer() else {
            return;
        };
        changer.cursor = Some(KeyLine::ResetAll);
        if !changer.confirm_all {
            changer.confirm_all = true;
            changer.note = None;
            cx.notify();
            return;
        }
        let said = "Every key is Kennel's own again".to_string();
        self.save_keys(keys::default_keys(SYSTEM), KeyLine::ResetAll, said, cx);
    }

    fn save_keys(
        &mut self,
        after: Vec<Vec<Key>>,
        line: KeyLine,
        said: String,
        cx: &mut Context<Workspace>,
    ) {
        let saved = keys::save(after, cx);
        let failed = saved.is_err();
        if let Some(changer) = self.key_changer() {
            changer.stop();
            changer.confirm_all = false;
            match saved {
                Ok(()) => {
                    changer.note = None;
                    if !said.is_empty() {
                        changer.note(line, said, false);
                    }
                }
                Err(err) => changer.note(line, err, true),
            }
        }
        // The file may have changed by hand: read what it says now.
        if failed {
            self.reread_keys(cx);
        }
        cx.notify();
    }

    pub(super) fn record_key(&mut self, at: usize, cx: &mut Context<Workspace>) {
        if let Some(changer) = self.key_changer() {
            changer.cursor = Some(KeyLine::Action(at));
            changer.recording = Some(at);
            changer.taken = None;
            changer.note = None;
            changer.confirm_all = false;
            cx.notify();
        }
    }

    // Enter on the list.
    pub(super) fn key_list_enter(&mut self, cx: &mut Context<Workspace>) {
        let cursor = self.key_changer().and_then(|c| c.cursor);
        match cursor {
            Some(KeyLine::Action(at)) => self.record_key(at, cx),
            Some(KeyLine::ResetAll) => self.reset_all(cx),
            None => {}
        }
    }

    // Esc on the list takes back a reset all that was asked for.
    pub(super) fn key_list_escape(&mut self, cx: &mut Context<Workspace>) -> bool {
        match self.key_changer() {
            Some(changer) if changer.confirm_all => {
                changer.confirm_all = false;
                cx.notify();
                true
            }
            _ => false,
        }
    }

    // The keys the list takes itself: up and down move, backspace or delete
    // puts the action back on its own keys.
    pub(super) fn key_list_key(&mut self, key: &str, cx: &mut Context<Workspace>) -> bool {
        let Some(changer) = self.key_changer() else {
            return false;
        };
        if changer.cursor.is_none() {
            return false;
        }
        match key {
            "up" => changer.step(-1),
            "down" => changer.step(1),
            "backspace" | "delete" => {
                if let Some(KeyLine::Action(at)) = changer.cursor {
                    self.reset_key(at, cx);
                }
                return true;
            }
            _ => return false,
        }
        self.reveal_key_cursor();
        cx.notify();
        true
    }

    pub(super) fn reveal_key_cursor(&self) {
        if let Some(Overlay::Settings(page)) = &self.overlay
            && let Some(row) = page.keys.cursor_row()
        {
            page.scroll.scroll_to_item(row);
        }
    }

    // What the keys' heading offers while the list has the keys:
    // (key, words, what a click does).
    pub(super) fn key_footer(&self) -> Vec<(&'static str, &'static str, FooterClick)> {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return Vec::new();
        };
        let changer = &page.keys;
        if let Some(at) = changer.recording {
            return changer
                .taken
                .iter()
                .map(|key| ("enter", held_action(at, key), FooterClick::Swap))
                .collect();
        }
        match changer.cursor {
            Some(KeyLine::ResetAll) if changer.confirm_all => {
                vec![("enter", "Reset Every Key", FooterClick::ResetAll)]
            }
            Some(KeyLine::ResetAll) => vec![("enter", "Reset All", FooterClick::ResetAll)],
            Some(KeyLine::Action(at)) => {
                let mut offers = vec![("enter", "Change Key", FooterClick::Record(at))];
                if keys::now()[at] != keys::default_keys(SYSTEM)[at] {
                    offers.push(("backspace", "Reset", FooterClick::Reset(at)));
                }
                offers
            }
            None => Vec::new(),
        }
    }

    // Esc's words while the list has the keys.
    pub(super) fn key_footer_esc(&self) -> Option<&'static str> {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return None;
        };
        if page.keys.recording.is_some() {
            Some("Cancel")
        } else if page.keys.confirm_all {
            Some("Keep Them")
        } else {
            None
        }
    }

    // A click on the header's esc button while a key is awaited.
    pub(super) fn key_footer_cancel(&mut self, cx: &mut Context<Workspace>) -> bool {
        match self.key_changer() {
            Some(changer) if changer.recording.is_some() => {
                changer.stop();
                cx.notify();
                true
            }
            _ => self.key_list_escape(cx),
        }
    }

    pub(super) fn key_footer_click(&mut self, click: FooterClick, cx: &mut Context<Workspace>) {
        match click {
            FooterClick::Swap => self.swap_taken(cx),
            FooterClick::ResetAll => self.reset_all(cx),
            FooterClick::Reset(at) => self.reset_key(at, cx),
            FooterClick::Record(at) => self.record_key(at, cx),
        }
    }

    // The words under the list's heading: how it works, or what reset all
    // asks or did.
    pub(super) fn keys_description(&self, words: String) -> (String, bool) {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return (words, false);
        };
        if page.keys.confirm_all {
            return (
                format!(
                    "Every key back to Kennel's own? {} resets them, {} keeps them.",
                    keys::fixed("enter"),
                    keys::fixed("escape")
                ),
                false,
            );
        }
        match page.keys.note_on(KeyLine::ResetAll) {
            Some(note) => (note.text.clone(), note.error),
            None => (words, false),
        }
    }

    // Reset all, on the heading's right while any key isn't kennel's own.
    pub(super) fn reset_all_control(
        &self,
        focused: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return div().into_any_element();
        };
        if !any_changed() {
            return div().into_any_element();
        }
        let changer = &page.keys;
        let lit = focused && changer.cursor == Some(KeyLine::ResetAll);
        let (label, kind) = if changer.confirm_all {
            ("Reset Every Key", Kind::Danger)
        } else {
            ("Reset All", Kind::Secondary)
        };
        let gallery = page.gallery.clone();
        div()
            .relative()
            .flex_none()
            .child(
                button_with("keys-reset-all", label, kind, Size::Md, lit, t).on_click(cx.listener(
                    move |this, _, window, cx| {
                        window.focus(&gallery, cx);
                        this.reset_all(cx);
                    },
                )),
            )
            .when(lit, |el| el.child(button_ring(kind, lit, t)))
            .into_any_element()
    }

    // One line per action: its name, its keys, and a way back to its own.
    pub(super) fn key_lines(
        &self,
        actions: &[usize],
        focused: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Vec<(KeyLine, AnyElement)> {
        let now = keys::now();
        let defaults = keys::default_keys(SYSTEM);
        actions
            .iter()
            .map(|&i| {
                let line = self.action_line(i, focused, &now, &defaults, t, cx);
                (KeyLine::Action(i), line)
            })
            .collect()
    }

    fn action_line(
        &self,
        i: usize,
        focused: bool,
        now: &[Vec<Key>],
        defaults: &[Vec<Key>],
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return div().into_any_element();
        };
        let changer = &page.keys;
        let lit = focused && changer.cursor == Some(KeyLine::Action(i));
        let recording = changer.recording == Some(i);
        let changed = now[i] != defaults[i];
        let note: Option<(String, Hsla)> = if recording {
            Some(
                match (&changer.taken, changer.note_on(KeyLine::Action(i))) {
                    (Some(key), _) => (held_words(i, key, now), t.warn_text),
                    (None, Some(note)) => (note.text.clone(), t.danger_text),
                    (None, None) => (
                        format!("Press the new key. {} cancels.", keys::fixed("escape")),
                        t.text_muted,
                    ),
                },
            )
        } else {
            changer.note_on(KeyLine::Action(i)).map(|note| {
                let color = if note.error {
                    t.danger_text
                } else {
                    t.text_muted
                };
                (note.text.clone(), color)
            })
        };
        let keys_now: AnyElement = if recording {
            // The key held back waiting for enter, or the ask for one, in
            // the accent where its keys go.
            let asked = match &changer.taken {
                Some(key) => key.label(SYSTEM),
                None => "Press a key".to_string(),
            };
            badge(asked, Tone::Accent, t).into_any_element()
        } else if now[i].is_empty() {
            div()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("No key")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .justify_end()
                .gap(px(S6))
                .children(labels(&now[i]).iter().map(|label| keycap(label, t)))
                .into_any_element()
        };
        // Only a key you changed has the way back, and no room is kept for
        // it on the others, so their keys reach the row's end.
        let reset = (changed && !recording).then(|| {
            let own = match labels(&defaults[i]).as_slice() {
                [] => "no key".to_string(),
                own => own.join(", "),
            };
            let back = format!("Back to {own}");
            icon_button(("key-reset", i), RESET_ICON, &back, t)
                .tooltip(tooltip(back, None))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(move |this, _, _, cx| this.reset_key(i, cx)))
        });
        let hover = if lit || recording {
            t.selected_hover
        } else {
            t.hover
        };
        let gallery = page.gallery.clone();
        div()
            .id(("key-line", i))
            .named_group(ENTRIES[i].name)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S12))
            // As tall as a row with the reset button and its margin, so a
            // key changed or not, every row is one height.
            .min_h(px(H_ICON_BUTTON + 2. * S2 + 2. * S4))
            .py(px(S4))
            // In its list card (settings.rs, Page::list_row), 4 px in: the
            // words line up with the settings' words on the cards above,
            // the keys and the reset button with their controls, and the
            // fill's corners follow the card's.
            .px(px(S8))
            .rounded(px(R_XS))
            .when(recording && !lit, |el| el.bg(t.selected))
            .when(lit, |el| lift(el, t))
            .hover(move |s| s.bg(hover))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(S2))
                    .child(
                        div()
                            .truncate()
                            .typ(Type::Body)
                            .text_color(t.text_primary)
                            .child(ENTRIES[i].name),
                    )
                    // Keys named in it are drawn as keycaps.
                    .children(note.map(|(text, color)| prose(&text, Type::Small, color, t))),
            )
            .child(keys_now)
            .children(reset)
            .on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&gallery, cx);
                if let Some(Overlay::Settings(page)) = &mut this.overlay {
                    page.cursor = None;
                }
                this.record_key(i, cx);
            }))
            .tooltip(tooltip("Click, then press the new key", None))
            .tooltip_show_delay(tooltip_delay())
            .into_any_element()
    }
}

// What a button the keys' heading offers does.
#[derive(Clone, Copy)]
pub enum FooterClick {
    Swap,
    ResetAll,
    Reset(usize),
    Record(usize),
}

// Why a key pressed for `at` waits for enter: what is wrong with it, then
// who has it. "ctrl+shift+t is already “reopen the tab you closed”. enter
// swaps, so that gets alt+n; esc cancels"
fn held_words(at: usize, key: &Key, now: &[Vec<Key>]) -> String {
    let entry = &ENTRIES[at];
    let mut said: Vec<String> = keymap_file::check(key, entry.id, entry, SYSTEM)
        .ok()
        .flatten()
        .into_iter()
        .collect();
    let owners = keys::owners(now, at, key);
    let enter = match owners.first() {
        None => format!("{} uses it anyway", keys::fixed("enter")),
        Some(&first) => {
            let more = match owners.len() {
                1 => String::new(),
                n => format!(" and {} more", n - 1),
            };
            said.push(format!(
                "{} is already “{}”{more}",
                key.label(SYSTEM),
                ENTRIES[first].name
            ));
            let after = keys::given(now, at, key, true, SYSTEM);
            let gets: Vec<String> = after[first]
                .iter()
                .filter(|k| !now[first].contains(k))
                .map(|k| k.label(SYSTEM))
                .collect();
            if gets.is_empty() {
                format!("{} moves it here", keys::fixed("enter"))
            } else {
                format!(
                    "{} swaps, so that gets {}",
                    keys::fixed("enter"),
                    gets.join(", ")
                )
            }
        }
    };
    said.push(format!("{enter}; {} cancels", keys::fixed("escape")));
    sentences(said)
}

// Notes of more than one sentence end each with a period, the last too.
// A part may already end in one, as keys.json's warnings do.
fn sentences(said: Vec<String>) -> String {
    let parts: Vec<&str> = said.iter().map(|s| s.trim_end_matches('.')).collect();
    match parts.len() {
        0 | 1 => said.concat(),
        _ => parts.join(". ") + ".",
    }
}

// What enter does with a key held back: the word its button says.
fn held_action(at: usize, key: &Key) -> &'static str {
    if keys::owners(&keys::now(), at, key).is_empty() {
        "Use It"
    } else {
        "Swap"
    }
}
