use gpui_kit::{App, Global, Keystroke, Modifiers};
use kennel::keys::{self, KeyCode, KeyEvent, KeyModifiers};
use kennel::term::Modes;

use crate::platform::System;
use crate::prefs::OptionAsMeta;

// The setting, where the terminal reads it on each key; the workspace keeps
// it up to date.
impl Global for OptionAsMeta {}

// What a key press is to the terminal.
#[derive(Debug, PartialEq)]
pub enum Press {
    // Typed text, which the platform delivers through the input handler.
    Text,
    // A key the terminal encodes itself (key_bytes), as this keystroke.
    Key(Keystroke),
}

// How each system's keyboard reaches the terminal. `prefers_text` is GPUI's
// word that a press with modifiers types a character, and `alt_sides` asks
// which Alt (Option) keys are held, as (left, right), when that matters.
//
// - Plain and shifted text is text everywhere (see is_text).
// - Windows reports AltGr as ctrl+alt, so ctrl+alt+q is @ on a German
//   layout: when GPUI says it types, it is text, never ctrl+alt+q.
// - On a Mac, Option with a character key types (option+e then e is é)
//   unless "use option as meta" takes that side; then it is alt+key, the
//   way Alt is on the others, sending the key without Option's character.
pub fn read(
    keystroke: &Keystroke,
    prefers_text: bool,
    system: System,
    option: OptionAsMeta,
    alt_sides: impl FnOnce() -> Option<(bool, bool)>,
) -> Press {
    if is_text(keystroke) {
        return Press::Text;
    }
    let m = keystroke.modifiers;
    if prefers_text && types(keystroke) && !m.platform {
        return Press::Text;
    }
    let option_key = system == System::Mac
        && m.alt
        && !m.control
        && !m.platform
        && !m.function
        && keystroke.key.chars().count() == 1;
    if !option_key {
        return Press::Key(keystroke.clone());
    }
    if !option_is_meta(option, alt_sides()) {
        return Press::Text;
    }
    // The key without Option's character: with shift, a letter is its
    // capital, and GPUI has already turned other shifted keys into theirs.
    let key = &keystroke.key;
    let typed = if m.shift {
        key.to_uppercase()
    } else {
        key.clone()
    };
    Press::Key(Keystroke {
        key_char: Some(typed),
        ..keystroke.clone()
    })
}

// Whether Option held now is meta. A keyboard that doesn't say which side
// is held counts as either side.
fn option_is_meta(option: OptionAsMeta, sides: Option<(bool, bool)>) -> bool {
    match option {
        OptionAsMeta::Off => false,
        OptionAsMeta::Both => true,
        OptionAsMeta::Left => sides.is_none_or(|(left, _)| left),
        OptionAsMeta::Right => sides.is_none_or(|(_, right)| right),
    }
}

// Settings' "Open links with a plain click", where the terminal reads it on
// each hover and press; the workspace keeps it up to date.
pub struct PlainClick(pub bool);

impl Global for PlainClick {}

pub fn plain_click(cx: &App) -> bool {
    cx.try_global::<PlainClick>().is_none_or(|on| on.0)
}

// Whether the modifier that makes a click open a link, file or image is
// held: cmd on a Mac, as in its terminals, ctrl elsewhere.
pub fn link_held(mods: Modifiers, system: System) -> bool {
    match system {
        System::Mac => mods.platform,
        System::Linux | System::Windows => mods.control,
    }
}

// That click, as hints write it.
pub fn link_click(system: System) -> &'static str {
    match system {
        System::Mac => "⌘-click",
        System::Linux | System::Windows => "ctrl+click",
    }
}

// Plain text (no modifiers beyond shift) is left to the platform's text
// input path, which delivers it through the input handler; that keeps
// compose and dead keys working. Handling it here as well would type it twice.
pub fn is_text(keystroke: &Keystroke) -> bool {
    keystroke.modifiers.is_subset_of(&Modifiers::shift()) && types(keystroke)
}

// Whether the key types a printable character. A Mac reports enter as "\n"
// and tab as "\t"; those are keys the terminal encodes (enter is CR), since
// the input handler would send a bare LF or nothing at all.
fn types(keystroke: &Keystroke) -> bool {
    keystroke
        .key_char
        .as_ref()
        .is_some_and(|typed| !typed.chars().any(char::is_control))
}

// The keys that move about a prompt and edit it the way a Mac's text
// fields do (keys.rs: line-start and the rest of them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    LineStart,
    LineEnd,
    WordBack,
    WordForward,
    DeleteToLineStart,
}

// What an Edit sends, as a Mac's terminals send it: ctrl+a and ctrl+e for
// the line's ends, which shells, claude and codex all read; esc b and esc f
// for words, readline's alt+b and alt+f; ctrl+u back to the line's start. A
// full-screen program gets home and end for the line's ends, since there
// ctrl+a and ctrl+e mean other things (vim counts up with ctrl+a), and
// alt+left and alt+right for words, as option with an arrow sent before
// these keys, which tmux and editors bind (M-Left).
pub fn edit_bytes(edit: Edit, modes: Modes) -> Vec<u8> {
    let named = |key: &str, modifiers: Modifiers| {
        let keystroke = Keystroke {
            modifiers,
            key: key.into(),
            key_char: None,
        };
        key_bytes(&keystroke, modes).unwrap_or_default()
    };
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    match edit {
        Edit::LineStart if modes.alt_screen => named("home", Modifiers::default()),
        Edit::LineEnd if modes.alt_screen => named("end", Modifiers::default()),
        Edit::WordBack if modes.alt_screen => named("left", alt),
        Edit::WordForward if modes.alt_screen => named("right", alt),
        Edit::LineStart => vec![0x01],
        Edit::LineEnd => vec![0x05],
        Edit::WordBack => b"\x1bb".to_vec(),
        Edit::WordForward => b"\x1bf".to_vec(),
        Edit::DeleteToLineStart => vec![0x15],
    }
}

// Whether the key is ctrl+c and nothing more, which on Windows copies a
// selection (platform::ctrl_c). ctrl+shift+c is the copy key itself.
pub fn is_ctrl_c(keystroke: &Keystroke) -> bool {
    keystroke.modifiers == Modifiers::control() && keystroke.key.eq_ignore_ascii_case("c")
}

// Shift+PageUp and Shift+PageDown scroll kennel's own scrollback: the
// direction, in pages, or None for every other key.
pub fn scrollback(keystroke: &Keystroke) -> Option<i32> {
    let m = keystroke.modifiers;
    if !m.shift || m.control || m.alt || m.platform {
        return None;
    }
    match keystroke.key.as_str() {
        "pageup" => Some(1),
        "pagedown" => Some(-1),
        _ => None,
    }
}

// The bytes for a key the terminal handles itself, by the xterm-style rules
// in `kennel::keys`: Shift+Enter is ESC CR, Alt prefixes ESC, Ctrl+letter is
// a C0 byte.
pub fn key_bytes(keystroke: &Keystroke, modes: Modes) -> Option<Vec<u8>> {
    keys::encode(&key_event(keystroke)?, modes.app_cursor)
}

fn key_event(keystroke: &Keystroke) -> Option<KeyEvent> {
    let m = keystroke.modifiers;
    // Super and Fn combinations belong to the desktop, not the program.
    if m.platform || m.function {
        return None;
    }
    let mut mods = KeyModifiers::NONE;
    for (held, flag) in [
        (m.control, KeyModifiers::CONTROL),
        (m.alt, KeyModifiers::ALT),
        (m.shift, KeyModifiers::SHIFT),
    ] {
        if held {
            mods |= flag;
        }
    }
    Some(KeyEvent::new(code(keystroke)?, mods))
}

fn code(keystroke: &Keystroke) -> Option<KeyCode> {
    let key = keystroke.key.as_str();
    let code = match key {
        "enter" => KeyCode::Enter,
        "tab" => KeyCode::Tab,
        "backspace" => KeyCode::Backspace,
        "escape" => KeyCode::Esc,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "insert" => KeyCode::Insert,
        "delete" => KeyCode::Delete,
        "space" => KeyCode::Char(' '),
        _ => return function_key(key).or_else(|| char_key(keystroke)),
    };
    Some(code)
}

// "f1".."f12"; the plain letter f is a char.
fn function_key(key: &str) -> Option<KeyCode> {
    let n: u8 = key.strip_prefix('f')?.parse().ok()?;
    (1..=12).contains(&n).then_some(KeyCode::F(n))
}

fn char_key(keystroke: &Keystroke) -> Option<KeyCode> {
    // With Ctrl held the typed char is a control code or missing, so the key
    // name says which letter it was. Otherwise key_char has the layout's char
    // (Alt+Shift+a is "A", Alt+2 on a French layout is "é").
    let typed = keystroke
        .key_char
        .as_deref()
        .filter(|_| !keystroke.modifiers.control);
    let mut chars = typed.unwrap_or(&keystroke.key).chars();
    let c = chars.next()?;
    chars.next().is_none().then_some(KeyCode::Char(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kennel::term::Mouse;

    const NORMAL: Modes = Modes {
        app_cursor: false,
        bracketed_paste: false,
        mouse: Mouse::Off,
        sgr_mouse: false,
        alt_screen: false,
        alt_scroll: false,
        focus: false,
    };

    const APP_CURSOR: Modes = Modes {
        app_cursor: true,
        ..NORMAL
    };

    // What the Linux platform reports: letters come lowercase with shift
    // set, symbols drop shift, and control keys have no key_char.
    fn stroke(mods: &str, key: &str, key_char: Option<&str>) -> Keystroke {
        let has = |m| mods.split('-').any(|part| part == m);
        Keystroke {
            modifiers: Modifiers {
                control: has("ctrl"),
                alt: has("alt"),
                shift: has("shift"),
                platform: has("super"),
                function: has("fn"),
            },
            key: key.into(),
            key_char: key_char.map(String::from),
        }
    }

    fn bytes(mods: &str, key: &str, key_char: Option<&str>) -> Option<Vec<u8>> {
        key_bytes(&stroke(mods, key, key_char), NORMAL)
    }

    #[test]
    fn plain_and_shifted_text_goes_to_the_input_handler() {
        assert!(is_text(&stroke("", "a", Some("a"))));
        assert!(is_text(&stroke("shift", "a", Some("A"))));
        assert!(is_text(&stroke("", "!", Some("!"))));
        assert!(is_text(&stroke("", "space", Some(" "))));
        assert!(is_text(&stroke("shift", "space", Some(" "))));
        assert!(!is_text(&stroke("alt", "a", Some("a"))));
        assert!(!is_text(&stroke("ctrl", "a", None)));
        assert!(!is_text(&stroke("shift", "enter", None)));
        assert!(!is_text(&stroke("", "escape", None)));
    }

    // A Mac reports enter and tab with a control character as key_char;
    // they still have to reach the program as keys, enter as CR.
    #[test]
    fn enter_and_tab_are_keys_on_a_mac() {
        let mac =
            |prefers, k: &Keystroke| read_on(System::Mac, OptionAsMeta::Off, None, prefers, k);
        for prefers in [false, true] {
            let cases: [(&str, &str, &str, &[u8]); 4] = [
                ("", "enter", "\n", b"\r"),
                ("shift", "enter", "\n", b"\x1b\r"),
                ("", "tab", "\t", b"\t"),
                ("shift", "tab", "\t", b"\x1b[Z"),
            ];
            for (mods, key, typed, want) in cases {
                let k = stroke(mods, key, Some(typed));
                assert!(!is_text(&k), "{k:?}");
                assert_eq!(sent(mac(prefers, &k)), Some(want.to_vec()), "{k:?}");
            }
        }
        assert_eq!(mac(false, &stroke("", "space", Some(" "))), Press::Text);
    }

    #[test]
    fn editing_keys_follow_the_tui_rules() {
        let cases: [(&str, &str, &[u8]); 12] = [
            ("", "enter", b"\r"),
            ("shift", "enter", b"\x1b\r"),
            ("alt", "enter", b"\x1b\r"),
            ("ctrl", "enter", b"\r"),
            ("", "tab", b"\t"),
            ("shift", "tab", b"\x1b[Z"),
            ("", "backspace", b"\x7f"),
            ("ctrl", "backspace", b"\x08"),
            ("alt", "backspace", b"\x1b\x7f"),
            ("", "escape", b"\x1b"),
            ("", "delete", b"\x1b[3~"),
            ("shift", "pageup", b"\x1b[5;2~"),
        ];
        for (mods, key, want) in cases {
            assert_eq!(
                bytes(mods, key, None).as_deref(),
                Some(want),
                "{mods}-{key}"
            );
        }
    }

    #[test]
    fn only_a_bare_ctrl_c_can_copy_a_selection() {
        assert!(is_ctrl_c(&stroke("ctrl", "c", None)));
        assert!(!is_ctrl_c(&stroke("ctrl-shift", "c", None)));
        assert!(!is_ctrl_c(&stroke("ctrl-alt", "c", None)));
        assert!(!is_ctrl_c(&stroke("", "c", Some("c"))));
        assert!(!is_ctrl_c(&stroke("ctrl", "v", None)));
    }

    #[test]
    fn ctrl_uses_the_key_name() {
        assert_eq!(bytes("ctrl", "c", None), Some(vec![0x03]));
        assert_eq!(bytes("ctrl-shift", "c", None), Some(vec![0x03]));
        assert_eq!(bytes("ctrl", "v", None), Some(vec![0x16]));
        assert_eq!(bytes("ctrl", "[", None), Some(vec![0x1b]));
        assert_eq!(bytes("ctrl", "space", Some(" ")), Some(vec![0x00]));
        assert_eq!(bytes("ctrl-alt", "a", None), Some(vec![0x1b, 0x01]));
        assert_eq!(bytes("ctrl", "2", None), Some(vec![0x00]));
    }

    #[test]
    fn alt_prefixes_the_typed_char() {
        assert_eq!(bytes("alt", "x", Some("x")), Some(b"\x1bx".to_vec()));
        assert_eq!(bytes("alt-shift", "x", Some("X")), Some(b"\x1bX".to_vec()));
        assert_eq!(bytes("alt", "1", Some("1")), Some(b"\x1b1".to_vec()));
        assert_eq!(bytes("alt", "!", Some("!")), Some(b"\x1b!".to_vec()));
        assert_eq!(
            bytes("alt", "2", Some("é")),
            Some("\x1bé".as_bytes().to_vec())
        );
        assert_eq!(bytes("alt", "space", Some(" ")), Some(b"\x1b ".to_vec()));
    }

    #[test]
    fn cursor_keys_follow_app_cursor_mode() {
        let up = stroke("", "up", None);
        assert_eq!(key_bytes(&up, NORMAL), Some(b"\x1b[A".to_vec()));
        assert_eq!(key_bytes(&up, APP_CURSOR), Some(b"\x1bOA".to_vec()));
        let ctrl_left = stroke("ctrl", "left", None);
        assert_eq!(
            key_bytes(&ctrl_left, APP_CURSOR),
            Some(b"\x1b[1;5D".to_vec())
        );
        assert_eq!(bytes("", "home", None), Some(b"\x1b[H".to_vec()));
    }

    #[test]
    fn function_keys_but_not_the_letter_f() {
        assert_eq!(bytes("", "f1", None), Some(b"\x1bOP".to_vec()));
        assert_eq!(bytes("", "f12", None), Some(b"\x1b[24~".to_vec()));
        assert_eq!(bytes("shift", "f5", None), Some(b"\x1b[15;2~".to_vec()));
        assert_eq!(bytes("ctrl", "f", None), Some(vec![0x06]));
        assert_eq!(bytes("alt", "f", Some("f")), Some(b"\x1bf".to_vec()));
        assert_eq!(bytes("", "f13", None), None);
    }

    #[test]
    fn desktop_and_unknown_keys_send_nothing() {
        assert_eq!(bytes("super", "a", Some("a")), None);
        assert_eq!(bytes("fn", "up", None), None);
        assert_eq!(bytes("", "capslock", None), None);
        assert_eq!(bytes("", "back", None), None);
    }

    fn read_on(
        system: System,
        option: OptionAsMeta,
        sides: Option<(bool, bool)>,
        prefers_text: bool,
        keystroke: &Keystroke,
    ) -> Press {
        read(keystroke, prefers_text, system, option, || sides)
    }

    // The bytes a press sends, or None for text the platform types.
    fn sent(press: Press) -> Option<Vec<u8>> {
        match press {
            Press::Text => None,
            Press::Key(keystroke) => key_bytes(&keystroke, NORMAL),
        }
    }

    #[test]
    fn linux_reads_keys_as_it_always_has() {
        let linux =
            |prefers, k: &Keystroke| read_on(System::Linux, OptionAsMeta::Both, None, prefers, k);
        for k in [
            stroke("alt", "x", Some("x")),
            stroke("alt", "2", Some("é")),
            stroke("ctrl-alt", "a", None),
            stroke("ctrl", "c", None),
            stroke("", "enter", None),
        ] {
            assert_eq!(linux(false, &k), Press::Key(k.clone()), "{k:?}");
        }
        assert_eq!(linux(false, &stroke("shift", "a", Some("A"))), Press::Text);
    }

    #[test]
    fn altgr_on_windows_types_its_character() {
        let windows =
            |prefers, k: &Keystroke| read_on(System::Windows, OptionAsMeta::Off, None, prefers, k);
        // AltGr+q on a German layout: ctrl+alt, typing @.
        assert_eq!(
            windows(true, &stroke("ctrl-alt", "q", Some("@"))),
            Press::Text
        );
        assert_eq!(
            windows(true, &stroke("ctrl-alt-shift", "7", Some("{"))),
            Press::Text
        );
        // ctrl+alt+a on a US layout types nothing, so it stays a key.
        let plain = stroke("ctrl-alt", "a", None);
        assert_eq!(windows(false, &plain), Press::Key(plain.clone()));
        assert_eq!(sent(windows(false, &plain)), Some(vec![0x1b, 0x01]));
        // Alt alone is meta, as on Linux.
        assert_eq!(
            sent(windows(false, &stroke("alt", "b", Some("b")))),
            Some(b"\x1bb".to_vec())
        );
    }

    #[test]
    fn option_types_on_a_mac_unless_it_is_meta() {
        let mac = |option, sides, k: &Keystroke| read_on(System::Mac, option, sides, false, k);
        let f = stroke("alt", "f", Some("ƒ"));
        assert_eq!(mac(OptionAsMeta::Off, None, &f), Press::Text);
        assert_eq!(
            sent(mac(OptionAsMeta::Both, None, &f)),
            Some(b"\x1bf".to_vec())
        );
        // Shift makes the letter a capital; GPUI hands other shifted keys
        // over as the character itself.
        assert_eq!(
            sent(mac(
                OptionAsMeta::Both,
                None,
                &stroke("alt-shift", "f", Some("Ï"))
            )),
            Some(b"\x1bF".to_vec())
        );
        assert_eq!(
            sent(mac(
                OptionAsMeta::Both,
                None,
                &stroke("alt", "!", Some("⁄"))
            )),
            Some(b"\x1b!".to_vec())
        );
        // One side: the other side keeps typing.
        let left = Some((true, false));
        let right = Some((false, true));
        assert_eq!(mac(OptionAsMeta::Left, right, &f), Press::Text);
        assert_eq!(
            sent(mac(OptionAsMeta::Left, left, &f)),
            Some(b"\x1bf".to_vec())
        );
        assert_eq!(mac(OptionAsMeta::Right, left, &f), Press::Text);
        assert_eq!(
            sent(mac(OptionAsMeta::Right, right, &f)),
            Some(b"\x1bf".to_vec())
        );
        assert_eq!(
            sent(mac(OptionAsMeta::Left, None, &f)),
            Some(b"\x1bf".to_vec())
        );
        // Named keys and ctrl combinations are keys whatever the setting:
        // option+enter is claude's new line.
        for option in OptionAsMeta::ALL {
            assert_eq!(
                sent(mac(option, None, &stroke("alt", "enter", Some("\n")))),
                Some(b"\x1b\r".to_vec())
            );
            assert_eq!(
                sent(mac(option, None, &stroke("alt", "backspace", None))),
                Some(b"\x1b\x7f".to_vec())
            );
            assert_eq!(
                sent(mac(option, None, &stroke("ctrl-alt", "a", None))),
                Some(vec![0x1b, 0x01])
            );
            // cmd keys belong to kennel and the system.
            assert_eq!(
                sent(mac(option, None, &stroke("super-alt", "f", None))),
                None
            );
        }
    }

    #[test]
    fn links_open_with_cmd_on_a_mac_and_ctrl_elsewhere() {
        let ctrl = stroke("ctrl", "a", None).modifiers;
        let cmd = stroke("super", "a", None).modifiers;
        assert!(link_held(ctrl, System::Linux) && !link_held(cmd, System::Linux));
        assert!(link_held(ctrl, System::Windows) && !link_held(cmd, System::Windows));
        assert!(link_held(cmd, System::Mac) && !link_held(ctrl, System::Mac));
        assert_eq!(link_click(System::Linux), "ctrl+click");
        assert_eq!(link_click(System::Mac), "⌘-click");
    }

    #[test]
    fn line_and_word_keys_send_what_shells_and_agents_read() {
        let alt = Modes {
            alt_screen: true,
            ..NORMAL
        };
        let alt_cursor = Modes {
            alt_screen: true,
            ..APP_CURSOR
        };
        assert_eq!(edit_bytes(Edit::LineStart, NORMAL), [0x01]);
        assert_eq!(edit_bytes(Edit::LineEnd, NORMAL), [0x05]);
        assert_eq!(edit_bytes(Edit::WordBack, NORMAL), b"\x1bb");
        assert_eq!(edit_bytes(Edit::WordForward, NORMAL), b"\x1bf");
        assert_eq!(edit_bytes(Edit::DeleteToLineStart, NORMAL), [0x15]);
        // A full-screen program gets home and end, in its cursor mode.
        assert_eq!(edit_bytes(Edit::LineStart, alt), b"\x1b[H");
        assert_eq!(edit_bytes(Edit::LineEnd, alt), b"\x1b[F");
        assert_eq!(edit_bytes(Edit::LineStart, alt_cursor), b"\x1bOH");
        // And option with an arrow as it went before, for tmux's M-Left.
        assert_eq!(edit_bytes(Edit::WordBack, alt), b"\x1b[1;3D");
        assert_eq!(edit_bytes(Edit::WordForward, alt), b"\x1b[1;3C");
        assert_eq!(edit_bytes(Edit::WordForward, alt_cursor), b"\x1b[1;3C");
        assert_eq!(edit_bytes(Edit::DeleteToLineStart, alt), [0x15]);
    }

    #[test]
    fn shift_page_keys_scroll_back() {
        assert_eq!(scrollback(&stroke("shift", "pageup", None)), Some(1));
        assert_eq!(scrollback(&stroke("shift", "pagedown", None)), Some(-1));
        assert_eq!(scrollback(&stroke("", "pageup", None)), None);
        assert_eq!(scrollback(&stroke("ctrl-shift", "pageup", None)), None);
    }
}
