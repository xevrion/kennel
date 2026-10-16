use gpui_kit::{Keystroke, Modifiers};
use kennel::keys::{self, KeyCode, KeyEvent, KeyModifiers};
use kennel::term::Modes;

// Plain text (no modifiers beyond shift) is left to the platform's text
// input path, which delivers it through the input handler; that keeps
// compose and dead keys working. Handling it here as well would type it twice.
pub fn is_text(keystroke: &Keystroke) -> bool {
    keystroke.modifiers.is_subset_of(&Modifiers::shift()) && keystroke.key_char.is_some()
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

// The bytes for a key the terminal handles itself, with the same rules as
// the TUI: Shift+Enter is ESC CR, Alt prefixes ESC, Ctrl+letter is a C0 byte.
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

    #[test]
    fn shift_page_keys_scroll_back() {
        assert_eq!(scrollback(&stroke("shift", "pageup", None)), Some(1));
        assert_eq!(scrollback(&stroke("shift", "pagedown", None)), Some(-1));
        assert_eq!(scrollback(&stroke("", "pageup", None)), None);
        assert_eq!(scrollback(&stroke("ctrl-shift", "pageup", None)), None);
    }
}
