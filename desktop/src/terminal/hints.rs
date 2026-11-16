// Keyboard hints: the hints key labels every path, URL, git hash and
// session id in view (kennel::hints finds them), and typing a label opens
// that one: a path in your editor at its line, a URL in the browser, a
// session id in its tab, while a hash is copied. With shift on a label's key
// it is copied instead, and w before a label asks "Who wrote this?" about a
// file. Until a pick or esc the keys are the labels', never the program's.
//
// The targets are found once, when the key is pressed. While the labels are
// up, each frame checks that the text under every one is still what was
// found there: new output that scrolls the screen, scrolling back or a
// resize moves the text, and a label left over other text would open or
// copy the wrong thing, so any of those puts them away.

use std::cell::Cell;
use std::time::Instant;

use gpui_kit::*;
use kennel::file_links::Spot;
use kennel::hints::{self, Kind, Shown, Typed};
use kennel::term::Screen;

use super::find::Hit;
use super::spots::{self, Target};
use super::{TerminalEvent, TerminalView};
use crate::open_file::Place;
use crate::platform::{self, process};
use crate::ui::controls::keycap_label;
use crate::ui::motion::{self, Fade};
use crate::ui::style::px;
use crate::ui::style::{S8, S12};
use crate::ui::theme;

gpui_kit::actions!(terminal, [ShowHints]);

// What a pick asks of the workspace, which has the toasts, the tabs and
// "Who wrote this?".
#[derive(Clone, Debug, PartialEq)]
pub enum Picked {
    Copied(String),
    Session(String),
    Who(Place),
    // The hints key found nothing to label.
    Nothing,
    // A path picked that isn't there, as written.
    Missing(String),
}

pub(super) struct Hints {
    shown: Vec<Shown>,
    // labels[i] is shown[i]'s.
    labels: Vec<String>,
    keys: Keys,
    // What the labels were laid out on: lines scrolled back and the grid's
    // size. Either changing puts them away (refresh_hints).
    scrolled: usize,
    size: (u16, u16),
    fade: Cell<Fade>,
}

impl Hints {
    // Labels laid out on `screen` as it is now.
    fn new(shown: Vec<Shown>, labels: Vec<String>, screen: &Screen, fade: Fade) -> Hints {
        Hints {
            shown,
            labels,
            keys: Keys::default(),
            scrolled: screen.scrolled(),
            size: screen.size(),
            fade: Cell::new(fade),
        }
    }

    // Whether the text the labels name has moved from under them.
    fn moved(&self, screen: &Screen) -> bool {
        self.scrolled != screen.scrolled()
            || self.size != screen.size()
            || !hints::still_shown(&self.shown, &screen.shown_lines())
    }

    // Whether the labels go: the text moved, or a dialog, a menu or another
    // tab took the keys. The labels draw above everything (render_hints), so
    // left up they would paint over that dialog, and its keys never reach
    // them to close them.
    fn gone(&self, screen: &Screen, focused: bool) -> bool {
        !focused || self.moved(screen)
    }
}

// The keys typed so far.
#[derive(Clone, Debug, Default, PartialEq)]
struct Keys {
    typed: String,
    // shifted[i]: whether shift was held for typed's key i, so backspace
    // takes back only that key's.
    shifted: Vec<bool>,
    who: bool,
}

// What one key press does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    // Taken: wait for the next key.
    Wait,
    Close,
    Pick { index: usize, copy: bool, who: bool },
    // Not the labels': they go, and the key goes on as it would have.
    PassOn,
}

// `files[i]`: whether label i is a file, the only kind w can ask about.
fn step(keys: &mut Keys, labels: &[String], files: &[bool], key: &str, mods: Modifiers) -> Step {
    // ctrl+c and ctrl+d are what people press to get out of something; sent
    // on, they would interrupt the agent's turn or end the shell.
    let only_ctrl = mods.control && !(mods.alt || mods.platform || mods.function);
    if only_ctrl && matches!(key, "c" | "d") {
        return Step::Close;
    }
    if mods.control || mods.alt || mods.platform || mods.function {
        return Step::PassOn;
    }
    match key {
        "escape" => return Step::Close,
        "backspace" => {
            if keys.typed.pop().is_none() {
                keys.who = false;
            }
            keys.shifted.pop();
            return Step::Wait;
        }
        _ => {}
    }
    let key = key.to_ascii_lowercase();
    if key == "w" && keys.typed.is_empty() {
        keys.who = !keys.who;
        return Step::Wait;
    }
    if key.chars().count() != 1 || !hints::KEYS.contains(key.as_str()) {
        return Step::Wait;
    }
    let typed = format!("{}{key}", keys.typed);
    match hints::typed(labels, &typed) {
        Typed::Picked(index) if keys.who && !files[index] => Step::Wait,
        Typed::Picked(index) => Step::Pick {
            index,
            copy: mods.shift || keys.shifted.contains(&true),
            who: keys.who,
        },
        Typed::Partial => {
            keys.typed = typed;
            keys.shifted.push(mods.shift);
            Step::Wait
        }
        Typed::Nothing => Step::Wait,
    }
}

// Whether a target names a file, written out or as a file:// link.
fn is_file(kind: &Kind) -> bool {
    match kind {
        Kind::File { .. } => true,
        Kind::Url(url) => spots::link_spot(url, platform::SYSTEM).is_some(),
        _ => false,
    }
}

impl TerminalView {
    // The hints key: labels what is in view, or pressed again puts them away.
    pub(super) fn show_hints(
        &mut self,
        _: &ShowHints,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hints.take().is_some() {
            cx.notify();
            return;
        }
        let shown = hints::on_screen(&self.screen.shown_lines());
        if shown.is_empty() {
            cx.emit(TerminalEvent::Picked(Picked::Nothing));
            return;
        }
        let (_, rows) = self.screen.size();
        // Claude hides the cursor and draws its own prompt near the bottom.
        let prompt = self
            .screen
            .cursor()
            .map_or(rows.saturating_sub(1), |(_, row)| row);
        let starts: Vec<(u16, u16)> = shown
            .iter()
            .map(|s| s.spans.first().map_or((0, 0), |&(row, col, _)| (row, col)))
            .collect();
        let mut labels = vec![String::new(); shown.len()];
        let order = hints::nearest_first(&starts, prompt);
        for (label, i) in hints::labels(shown.len()).into_iter().zip(order) {
            labels[i] = label;
        }
        let mut fade = Fade::quick();
        fade.turn(true, motion::calm(window, cx));
        self.card = None;
        self.hints = Some(Hints::new(shown, labels, &self.screen, fade));
        cx.notify();
    }

    // A key while the labels are up: true when it was theirs.
    pub(super) fn hints_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(hints) = self.hints.as_mut() else {
            return false;
        };
        let files: Vec<bool> = hints
            .shown
            .iter()
            .map(|s| is_file(&s.target.kind))
            .collect();
        let step = step(
            &mut hints.keys,
            &hints.labels,
            &files,
            &keystroke.key,
            keystroke.modifiers,
        );
        cx.notify();
        match step {
            Step::Wait => true,
            Step::Close => {
                self.hints = None;
                true
            }
            Step::PassOn => {
                self.hints = None;
                false
            }
            Step::Pick { index, copy, who } => {
                let target = hints.shown[index].target.clone();
                self.hints = None;
                self.pick(target, copy, who, cx);
                true
            }
        }
    }

    fn pick(&mut self, target: hints::Target, copy: bool, who: bool, cx: &mut Context<Self>) {
        let copied = |text: String, cx: &mut Context<Self>| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            cx.emit(TerminalEvent::Picked(Picked::Copied(text)));
        };
        if copy {
            return copied(target.written, cx);
        }
        match target.kind {
            Kind::File { path, line, col } => {
                self.pick_file(Spot::File { path, line, col }, who, cx)
            }
            // A file:// link opens as the path it names, as a click does.
            Kind::Url(url) => match spots::link_spot(&url, platform::SYSTEM) {
                Some(spot) => self.pick_file(spot, who, cx),
                None => {
                    if let Some(target) = spots::url_target(&url) {
                        self.open_target(target, cx);
                    }
                }
            },
            Kind::Hash(id) => copied(id, cx),
            Kind::Session(id) => cx.emit(TerminalEvent::Picked(Picked::Session(id))),
        }
    }

    // A path is looked up on its own thread, as a click's is: on a share
    // that went away a stat can hang (see spots::on_own_thread).
    fn pick_file(&mut self, spot: Spot, who: bool, cx: &mut Context<Self>) {
        let written = match &spot {
            Spot::File { path, .. } => path.clone(),
            Spot::Pasted(_) => return,
        };
        let folders = self.folders(self.pty.pid().and_then(process::cwd));
        let home = self.links.home.clone();
        self.hint_lookup = Some(cx.spawn(async move |this, cx| {
            let disk = async move {
                spots::on_own_thread(move || spots::resolve_file(spot, &folders, &home))
                    .await
                    .flatten()
            };
            let timer = cx.background_executor().timer(spots::CLICK_WAIT);
            let found = futures_lite::future::or(disk, async move {
                timer.await;
                None
            })
            .await;
            let _ = this.update(cx, |this, cx| match found {
                Some(Target::File(place)) if who => {
                    cx.emit(TerminalEvent::Picked(Picked::Who(place)))
                }
                Some(Target::Image(path)) if who => {
                    let place = Place {
                        path,
                        line: None,
                        col: None,
                    };
                    cx.emit(TerminalEvent::Picked(Picked::Who(place)));
                }
                Some(target) => this.open_target(target, cx),
                None => cx.emit(TerminalEvent::Picked(Picked::Missing(written))),
            });
        }));
    }

    // Before the grid paints: text that scrolled, reflowed or was drawn over
    // is no longer what the labels name. This frame's labels were already
    // laid out in render, so another frame is asked for without them, or
    // an idle tab would go on showing labels that no longer take keys.
    pub(super) fn refresh_hints(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self
            .hints
            .as_ref()
            .is_some_and(|h| h.gone(&self.screen, focused))
        {
            self.hints = None;
            cx.notify();
        }
    }

    pub(super) fn hints_open(&self) -> bool {
        self.hints.is_some()
    }

    // The labeled targets' cells, tinted under the text like find's
    // matches. Those a typed key or w has ruled out go.
    pub(super) fn hint_hits(&self) -> Vec<Hit> {
        let Some(hints) = &self.hints else {
            return Vec::new();
        };
        hints
            .shown
            .iter()
            .zip(&hints.labels)
            .filter(|(shown, label)| live(&hints.keys, shown, label))
            .flat_map(|(shown, _)| {
                shown.spans.iter().map(|&(row, first, last)| Hit {
                    row,
                    first,
                    last,
                    current: false,
                })
            })
            .collect()
    }

    // The labels over the first cell of each target, the rest of each still
    // to type, and a line in the top right saying what keys do.
    pub(super) fn render_hints(&self, window: &mut Window, cx: &App) -> Vec<AnyElement> {
        let (Some(hints), Some(geometry)) = (self.hints.as_ref(), self.geometry) else {
            return Vec::new();
        };
        let mut fade = hints.fade.get();
        if fade.tick(Instant::now(), motion::slowed().unwrap_or(1.)) {
            window.request_animation_frame();
        }
        hints.fade.set(fade);
        let t = theme::tokens(cx).clone();
        let labels = hints
            .shown
            .iter()
            .zip(&hints.labels)
            .filter(|(shown, label)| live(&hints.keys, shown, label))
            .filter_map(|(shown, label)| {
                let &(row, col, _) = shown.spans.first()?;
                let at = geometry.cell_bounds(col, row, 1).origin;
                let rest = &label[hints.keys.typed.len()..];
                Some(anchored().position(at).child(keycap_label(rest, &t)))
            });
        let says = if hints.keys.who {
            "Who wrote this? Type a file's label".to_string()
        } else {
            "Type a label to open it. shift copies it, w first asks who wrote it".to_string()
        };
        let opacity = fade.opacity();
        let layer = div()
            .absolute()
            .top_0()
            .left_0()
            .opacity(opacity)
            .children(labels);
        let chip = div()
            .absolute()
            .top(px(S8))
            .right(px(S12))
            .opacity(opacity)
            .child(spots::file_chip(says, &t));
        vec![
            deferred(layer).with_priority(1).into_any_element(),
            chip.into_any_element(),
        ]
    }

    // Debug builds: the hints key, then `keys` typed one by one, an
    // uppercase letter with shift held, for KENNEL_DEMO's hints steps.
    #[cfg(debug_assertions)]
    pub fn demo_hints(&mut self, keys: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.hints.is_none() {
            self.show_hints(&ShowHints, window, cx);
        }
        for c in keys.chars() {
            let keystroke = Keystroke {
                modifiers: Modifiers {
                    shift: c.is_ascii_uppercase(),
                    ..Modifiers::default()
                },
                key: c.to_ascii_lowercase().to_string(),
                key_char: Some(c.to_string()),
            };
            self.hints_key(&keystroke, cx);
        }
    }
}

// Whether a label is still in play: it starts with what was typed, and
// after w it is a file's.
fn live(keys: &Keys, shown: &Shown, label: &str) -> bool {
    label.starts_with(keys.typed.as_str()) && (!keys.who || is_file(&shown.target.kind))
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui_kit's glob brings in a `test` macro that shadows
    // the built-in one.
    use super::{Fade, Hints, Keys, Modifiers, Screen, Step, hints, step};
    use kennel::term::{Colors, Rgb};

    fn labels() -> Vec<String> {
        hints::labels(10)
    }

    fn shift() -> Modifiers {
        Modifiers {
            shift: true,
            ..Modifiers::default()
        }
    }

    fn press(keys: &mut Keys, files: &[bool], key: &str, mods: Modifiers) -> Step {
        step(keys, &labels(), files, key, mods)
    }

    const FILES: [bool; 10] = [
        true, false, false, false, false, false, false, false, false, true,
    ];

    #[test]
    fn a_label_typed_picks_its_target_and_a_partial_one_waits() {
        let mut keys = Keys::default();
        let plain = Modifiers::default();
        assert_eq!(press(&mut keys, &FILES, "a", plain), Step::Wait);
        assert_eq!(keys.typed, "a");
        assert_eq!(
            press(&mut keys, &FILES, "s", plain),
            Step::Pick {
                index: 9,
                copy: false,
                who: false
            }
        );
        let mut keys = Keys::default();
        assert_eq!(
            press(&mut keys, &FILES, "d", plain),
            Step::Pick {
                index: 1,
                copy: false,
                who: false
            }
        );
    }

    #[test]
    fn shift_on_any_key_of_a_label_copies() {
        let mut keys = Keys::default();
        assert_eq!(press(&mut keys, &FILES, "a", shift()), Step::Wait);
        assert_eq!(
            press(&mut keys, &FILES, "s", Modifiers::default()),
            Step::Pick {
                index: 9,
                copy: true,
                who: false
            }
        );
        let mut keys = Keys::default();
        assert_eq!(
            press(&mut keys, &FILES, "S", shift()),
            Step::Pick {
                index: 0,
                copy: true,
                who: false
            }
        );
    }

    #[test]
    fn backspace_takes_back_the_shift_of_the_key_it_takes_back() {
        let mut keys = Keys::default();
        let plain = Modifiers::default();
        assert_eq!(press(&mut keys, &FILES, "A", shift()), Step::Wait);
        assert_eq!(press(&mut keys, &FILES, "backspace", plain), Step::Wait);
        assert_eq!(keys, Keys::default());
        assert_eq!(
            press(&mut keys, &FILES, "s", plain),
            Step::Pick {
                index: 0,
                copy: false,
                who: false
            }
        );
        // With three-key labels a key typed before the shifted one stays.
        let many = hints::labels(100);
        let files = [false; 100];
        let mut keys = Keys::default();
        step(&mut keys, &many, &files, "a", plain);
        assert_eq!(step(&mut keys, &many, &files, "A", shift()), Step::Wait);
        step(&mut keys, &many, &files, "backspace", plain);
        assert_eq!(keys.typed, "a");
        let index = many
            .iter()
            .position(|label| label.len() == 2 && label.starts_with('a'))
            .unwrap();
        assert_eq!(
            step(&mut keys, &many, &files, &many[index][1..], plain),
            Step::Pick {
                index,
                copy: false,
                who: false
            }
        );
    }

    #[test]
    fn w_first_asks_who_wrote_a_file_and_skips_what_is_not_one() {
        let mut keys = Keys::default();
        let plain = Modifiers::default();
        assert_eq!(press(&mut keys, &FILES, "w", plain), Step::Wait);
        assert!(keys.who);
        // "d" is a URL or a hash here: nothing happens.
        assert_eq!(press(&mut keys, &FILES, "d", plain), Step::Wait);
        assert_eq!(
            press(&mut keys, &FILES, "s", plain),
            Step::Pick {
                index: 0,
                copy: false,
                who: true
            }
        );
        // backspace takes w back once nothing else is typed.
        let mut keys = Keys::default();
        press(&mut keys, &FILES, "w", plain);
        press(&mut keys, &FILES, "a", plain);
        press(&mut keys, &FILES, "backspace", plain);
        assert!(keys.who && keys.typed.is_empty());
        press(&mut keys, &FILES, "backspace", plain);
        assert_eq!(keys, Keys::default());
    }

    #[test]
    fn esc_closes_and_keys_with_ctrl_alt_or_cmd_go_on_to_the_tab() {
        let mut keys = Keys::default();
        let plain = Modifiers::default();
        assert_eq!(press(&mut keys, &FILES, "escape", plain), Step::Close);
        for mods in [
            Modifiers {
                control: true,
                ..Modifiers::default()
            },
            Modifiers {
                alt: true,
                ..Modifiers::default()
            },
            Modifiers {
                platform: true,
                ..Modifiers::default()
            },
        ] {
            assert_eq!(press(&mut keys, &FILES, "x", mods), Step::PassOn);
        }
        // Other keys are swallowed, never typed into the program.
        for key in ["x", "enter", "1", "space", "ad"] {
            assert_eq!(press(&mut keys, &FILES, key, plain), Step::Wait, "{key}");
        }
    }

    #[test]
    fn ctrl_c_and_ctrl_d_close_the_labels_without_reaching_the_agent() {
        let ctrl = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        let ctrl_shift = Modifiers {
            shift: true,
            ..ctrl
        };
        for mods in [ctrl, ctrl_shift] {
            for key in ["c", "d"] {
                let mut keys = Keys::default();
                assert_eq!(press(&mut keys, &FILES, key, mods), Step::Close, "{key}");
            }
        }
        // With alt or cmd too it is some other key's, and goes on.
        let ctrl_alt = Modifiers { alt: true, ..ctrl };
        assert_eq!(
            press(&mut Keys::default(), &FILES, "c", ctrl_alt),
            Step::PassOn
        );
    }

    const COLORS: Colors = Colors {
        fg: Rgb {
            r: 0xcd,
            g: 0xd6,
            b: 0xf4,
        },
        bg: Rgb {
            r: 0x1e,
            g: 0x1e,
            b: 0x2e,
        },
    };

    fn labeled(screen: &Screen) -> Hints {
        let shown = hints::on_screen(&screen.shown_lines());
        let labels = hints::labels(shown.len());
        Hints::new(shown, labels, screen, Fade::quick())
    }

    #[test]
    fn labels_close_once_output_moves_the_text_under_them() {
        let mut screen = Screen::new(30, 3);
        screen.feed(b"0d3ae27 one\r\n13c03c2 two\r\n41d76e5", &COLORS);
        let up = labeled(&screen);
        assert_eq!(up.shown.len(), 3);
        assert!(!up.moved(&screen));
        // A spinner drawn beside them leaves them be.
        screen.feed(b"\x1b[3;12H|", &COLORS);
        assert!(!up.moved(&screen));
        // Two lines more scroll the screen: the first label's cells now hold
        // 41d76e5, and picking it would copy 0d3ae27.
        screen.feed(b"\r\nnext\r\nlast", &COLORS);
        assert!(up.moved(&screen));
    }

    #[test]
    fn labels_close_when_the_screen_is_scrolled_back_or_resized() {
        let mut screen = Screen::new(30, 3);
        screen.feed(b"a\r\nb\r\nc\r\nd\r\n0d3ae27", &COLORS);
        let up = labeled(&screen);
        screen.scroll(1);
        assert!(up.moved(&screen));
        screen.scroll_to_bottom();
        assert!(!up.moved(&screen));
        screen.resize(40, 3);
        assert!(up.moved(&screen));
    }

    #[test]
    fn labels_close_once_a_dialog_or_another_tab_takes_the_keys() {
        let mut screen = Screen::new(30, 3);
        screen.feed(b"0d3ae27 one", &COLORS);
        let up = labeled(&screen);
        assert!(!up.gone(&screen, true));
        assert!(up.gone(&screen, false));
    }
}
