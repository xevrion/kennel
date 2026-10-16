pub use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

const ESC: u8 = 0x1b;
const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";

pub fn encode(key: &KeyEvent, app_cursor: bool) -> Option<Vec<u8>> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let m = modifier_param(key.modifiers);
    let bytes = match key.code {
        KeyCode::Char(c) => with_alt(alt, &char_bytes(c, ctrl)),
        // Ghostty sends ESC CR for Shift+Enter, which crossterm reports as
        // Alt+Enter. Claude Code reads ESC CR as "insert newline".
        KeyCode::Enter if alt || shift => vec![ESC, b'\r'],
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Tab if shift => b"\x1b[Z".to_vec(),
        KeyCode::Tab => with_alt(alt, b"\t"),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace if ctrl => with_alt(alt, &[0x08]),
        KeyCode::Backspace => with_alt(alt, &[0x7f]),
        KeyCode::Esc => with_alt(alt, &[ESC]),
        KeyCode::Up => cursor(b'A', m, app_cursor),
        KeyCode::Down => cursor(b'B', m, app_cursor),
        KeyCode::Right => cursor(b'C', m, app_cursor),
        KeyCode::Left => cursor(b'D', m, app_cursor),
        KeyCode::Home => cursor(b'H', m, app_cursor),
        KeyCode::End => cursor(b'F', m, app_cursor),
        KeyCode::Insert => csi_tilde(2, m),
        KeyCode::Delete => csi_tilde(3, m),
        KeyCode::PageUp => csi_tilde(5, m),
        KeyCode::PageDown => csi_tilde(6, m),
        KeyCode::F(n @ 1..=4) => function(b"PQRS"[usize::from(n - 1)], m),
        KeyCode::F(n) => csi_tilde(f_code(n)?, m),
        _ => return None,
    };
    Some(bytes)
}

pub fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    let mut text = text.replace("\r\n", "\r").replace('\n', "\r");
    if !bracketed {
        return text.into_bytes();
    }
    while text.contains(PASTE_END) {
        text = text.replace(PASTE_END, "");
    }
    format!("{PASTE_START}{text}{PASTE_END}").into_bytes()
}

pub fn scroll(up: bool, col: u16, row: u16, sgr: bool) -> Vec<u8> {
    let button: u32 = if up { 64 } else { 65 };
    let x = u32::from(col) + 1;
    let y = u32::from(row) + 1;
    if sgr {
        return format!("\x1b[<{button};{x};{y}M").into_bytes();
    }
    // X10 packs each value into one byte offset by 32, so anything past
    // column 223 cannot be represented and is pinned to the last value.
    let byte = |v: u32| (32 + v).min(255) as u8;
    vec![ESC, b'[', b'M', byte(button), byte(x), byte(y)]
}

// An SGR mouse report. `button` is 0 left, 1 middle, 2 right, plus 32 while it
// is held and moving; 35 is motion with no button held.
pub fn mouse_report(button: u8, mods: KeyModifiers, col: u16, row: u16, release: bool) -> Vec<u8> {
    let mut code = button;
    if mods.contains(KeyModifiers::SHIFT) {
        code += 4;
    }
    if mods.contains(KeyModifiers::ALT) {
        code += 8;
    }
    if mods.contains(KeyModifiers::CONTROL) {
        code += 16;
    }
    let end = if release { 'm' } else { 'M' };
    format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes()
}

fn modifier_param(mods: KeyModifiers) -> u8 {
    let mut m = 1;
    if mods.contains(KeyModifiers::SHIFT) {
        m += 1;
    }
    if mods.contains(KeyModifiers::ALT) {
        m += 2;
    }
    if mods.contains(KeyModifiers::CONTROL) {
        m += 4;
    }
    m
}

fn with_alt(alt: bool, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    if alt {
        out.push(ESC);
    }
    out.extend_from_slice(bytes);
    out
}

fn char_bytes(c: char, ctrl: bool) -> Vec<u8> {
    if ctrl && let Some(b) = ctrl_byte(c) {
        return vec![b];
    }
    let mut buf = [0; 4];
    c.encode_utf8(&mut buf).as_bytes().to_vec()
}

// The digit rows match xterm, and also how crossterm decodes the raw bytes
// 0x00 and 0x1c..0x1f (as Ctrl+Space and Ctrl+4..7), so they round-trip.
fn ctrl_byte(c: char) -> Option<u8> {
    let b = match c {
        'a'..='z' => c as u8 - b'a' + 1,
        'A'..='Z' => c as u8 - b'A' + 1,
        '@' | ' ' | '2' => 0x00,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    };
    Some(b)
}

fn cursor(code: u8, m: u8, app_cursor: bool) -> Vec<u8> {
    match (m, app_cursor) {
        (1, true) => vec![ESC, b'O', code],
        (1, false) => vec![ESC, b'[', code],
        _ => csi_modified(1, m, code),
    }
}

fn function(code: u8, m: u8) -> Vec<u8> {
    if m == 1 {
        vec![ESC, b'O', code]
    } else {
        csi_modified(1, m, code)
    }
}

fn csi_tilde(n: u8, m: u8) -> Vec<u8> {
    if m == 1 {
        format!("\x1b[{n}~").into_bytes()
    } else {
        csi_modified(n, m, b'~')
    }
}

fn csi_modified(n: u8, m: u8, code: u8) -> Vec<u8> {
    let mut out = format!("\x1b[{n};{m}").into_bytes();
    out.push(code);
    out
}

fn f_code(n: u8) -> Option<u8> {
    let code = match n {
        5 => 15,
        6 => 17,
        7 => 18,
        8 => 19,
        9 => 20,
        10 => 21,
        11 => 23,
        12 => 24,
        _ => return None,
    };
    Some(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventState;

    const NONE: KeyModifiers = KeyModifiers::NONE;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
    const ALT: KeyModifiers = KeyModifiers::ALT;
    const CTRL: KeyModifiers = KeyModifiers::CONTROL;

    fn press(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    fn enc(code: KeyCode, mods: KeyModifiers) -> Option<Vec<u8>> {
        encode(&press(code, mods), false)
    }

    fn check(cases: &[(KeyCode, KeyModifiers, &[u8])], app_cursor: bool) {
        for &(code, mods, want) in cases {
            let got = encode(&press(code, mods), app_cursor);
            assert_eq!(
                got.as_deref(),
                Some(want),
                "{code:?} {mods:?} app_cursor={app_cursor}"
            );
        }
    }

    #[test]
    fn plain_chars_are_utf8() {
        check(
            &[
                (KeyCode::Char('a'), NONE, b"a"),
                (KeyCode::Char('Z'), SHIFT, b"Z"),
                (KeyCode::Char(' '), NONE, b" "),
                (KeyCode::Char('1'), NONE, b"1"),
                (KeyCode::Char('é'), NONE, "é".as_bytes()),
                (KeyCode::Char('日'), NONE, "日".as_bytes()),
                (KeyCode::Char('𝄞'), NONE, "𝄞".as_bytes()),
            ],
            false,
        );
    }

    #[test]
    fn ctrl_letters() {
        for (i, c) in ('a'..='z').enumerate() {
            let want = vec![i as u8 + 1];
            assert_eq!(enc(KeyCode::Char(c), CTRL), Some(want.clone()), "{c}");
            let upper = c.to_ascii_uppercase();
            assert_eq!(enc(KeyCode::Char(upper), CTRL), Some(want.clone()));
            assert_eq!(enc(KeyCode::Char(upper), CTRL | SHIFT), Some(want));
        }
    }

    #[test]
    fn ctrl_symbols_and_digits() {
        check(
            &[
                (KeyCode::Char('@'), CTRL, &[0x00]),
                (KeyCode::Char(' '), CTRL, &[0x00]),
                (KeyCode::Char('['), CTRL, &[0x1b]),
                (KeyCode::Char('\\'), CTRL, &[0x1c]),
                (KeyCode::Char(']'), CTRL, &[0x1d]),
                (KeyCode::Char('^'), CTRL, &[0x1e]),
                (KeyCode::Char('_'), CTRL, &[0x1f]),
                (KeyCode::Char('/'), CTRL, &[0x1f]),
                (KeyCode::Char('?'), CTRL, &[0x7f]),
                (KeyCode::Char('2'), CTRL, &[0x00]),
                (KeyCode::Char('3'), CTRL, &[0x1b]),
                (KeyCode::Char('4'), CTRL, &[0x1c]),
                (KeyCode::Char('5'), CTRL, &[0x1d]),
                (KeyCode::Char('6'), CTRL, &[0x1e]),
                (KeyCode::Char('7'), CTRL, &[0x1f]),
                (KeyCode::Char('8'), CTRL, &[0x7f]),
            ],
            false,
        );
    }

    #[test]
    fn ctrl_without_mapping_sends_the_char() {
        check(
            &[
                (KeyCode::Char('1'), CTRL, b"1"),
                (KeyCode::Char('9'), CTRL, b"9"),
                (KeyCode::Char('0'), CTRL, b"0"),
                (KeyCode::Char('.'), CTRL, b"."),
                (KeyCode::Char('é'), CTRL, "é".as_bytes()),
            ],
            false,
        );
    }

    #[test]
    fn alt_prefixes_esc() {
        check(
            &[
                (KeyCode::Char('x'), ALT, b"\x1bx"),
                (KeyCode::Char('X'), ALT | SHIFT, b"\x1bX"),
                (KeyCode::Char('.'), ALT, b"\x1b."),
                (KeyCode::Char('é'), ALT, "\x1bé".as_bytes()),
                (KeyCode::Char('a'), CTRL | ALT, b"\x1b\x01"),
                (KeyCode::Char('z'), CTRL | ALT, b"\x1b\x1a"),
                (KeyCode::Char(' '), CTRL | ALT, b"\x1b\x00"),
                (KeyCode::Char('?'), CTRL | ALT, b"\x1b\x7f"),
                (KeyCode::Char('7'), CTRL | ALT, b"\x1b\x1f"),
                (KeyCode::Char('1'), CTRL | ALT, b"\x1b1"),
            ],
            false,
        );
    }

    #[test]
    fn editing_keys() {
        check(
            &[
                (KeyCode::Enter, NONE, b"\r"),
                (KeyCode::Enter, CTRL, b"\r"),
                (KeyCode::Enter, SHIFT, b"\x1b\r"),
                (KeyCode::Enter, ALT, b"\x1b\r"),
                (KeyCode::Enter, ALT | SHIFT, b"\x1b\r"),
                (KeyCode::Enter, CTRL | ALT, b"\x1b\r"),
                (KeyCode::Tab, NONE, b"\t"),
                (KeyCode::Tab, ALT, b"\x1b\t"),
                (KeyCode::Tab, SHIFT, b"\x1b[Z"),
                (KeyCode::BackTab, NONE, b"\x1b[Z"),
                (KeyCode::BackTab, SHIFT, b"\x1b[Z"),
                (KeyCode::Backspace, NONE, &[0x7f]),
                (KeyCode::Backspace, SHIFT, &[0x7f]),
                (KeyCode::Backspace, ALT, &[0x1b, 0x7f]),
                (KeyCode::Backspace, CTRL, &[0x08]),
                (KeyCode::Backspace, CTRL | ALT, &[0x1b, 0x08]),
                (KeyCode::Esc, NONE, &[0x1b]),
                (KeyCode::Esc, ALT, &[0x1b, 0x1b]),
            ],
            false,
        );
    }

    #[test]
    fn cursor_keys_follow_cursor_mode() {
        let keys = [
            (KeyCode::Up, b'A'),
            (KeyCode::Down, b'B'),
            (KeyCode::Right, b'C'),
            (KeyCode::Left, b'D'),
            (KeyCode::Home, b'H'),
            (KeyCode::End, b'F'),
        ];
        for (code, last) in keys {
            assert_eq!(
                encode(&press(code, NONE), false),
                Some(vec![ESC, b'[', last])
            );
            assert_eq!(
                encode(&press(code, NONE), true),
                Some(vec![ESC, b'O', last])
            );
        }
    }

    #[test]
    fn modifier_arithmetic() {
        let cases = [
            (SHIFT, 2),
            (ALT, 3),
            (SHIFT | ALT, 4),
            (CTRL, 5),
            (SHIFT | CTRL, 6),
            (ALT | CTRL, 7),
            (SHIFT | ALT | CTRL, 8),
        ];
        for (mods, m) in cases {
            assert_eq!(modifier_param(mods), m);
            for app_cursor in [false, true] {
                let up = encode(&press(KeyCode::Up, mods), app_cursor);
                assert_eq!(up, Some(format!("\x1b[1;{m}A").into_bytes()));
                let end = encode(&press(KeyCode::End, mods), app_cursor);
                assert_eq!(end, Some(format!("\x1b[1;{m}F").into_bytes()));
            }
            let del = enc(KeyCode::Delete, mods);
            assert_eq!(del, Some(format!("\x1b[3;{m}~").into_bytes()));
            let f1 = enc(KeyCode::F(1), mods);
            assert_eq!(f1, Some(format!("\x1b[1;{m}P").into_bytes()));
            let f12 = enc(KeyCode::F(12), mods);
            assert_eq!(f12, Some(format!("\x1b[24;{m}~").into_bytes()));
        }
        assert_eq!(modifier_param(NONE), 1);
        assert_eq!(modifier_param(KeyModifiers::SUPER), 1);
    }

    #[test]
    fn modified_cursor_keys() {
        check(
            &[
                (KeyCode::Up, SHIFT, b"\x1b[1;2A"),
                (KeyCode::Down, ALT, b"\x1b[1;3B"),
                (KeyCode::Right, CTRL, b"\x1b[1;5C"),
                (KeyCode::Left, CTRL | SHIFT, b"\x1b[1;6D"),
                (KeyCode::Home, CTRL, b"\x1b[1;5H"),
                (KeyCode::End, SHIFT, b"\x1b[1;2F"),
            ],
            true,
        );
    }

    #[test]
    fn tilde_keys() {
        check(
            &[
                (KeyCode::Insert, NONE, b"\x1b[2~"),
                (KeyCode::Delete, NONE, b"\x1b[3~"),
                (KeyCode::PageUp, NONE, b"\x1b[5~"),
                (KeyCode::PageDown, NONE, b"\x1b[6~"),
                (KeyCode::Insert, SHIFT, b"\x1b[2;2~"),
                (KeyCode::Delete, CTRL, b"\x1b[3;5~"),
                (KeyCode::PageUp, ALT, b"\x1b[5;3~"),
                (KeyCode::PageDown, CTRL | ALT | SHIFT, b"\x1b[6;8~"),
            ],
            false,
        );
    }

    #[test]
    fn function_keys() {
        let plain: [&[u8]; 12] = [
            b"\x1bOP",
            b"\x1bOQ",
            b"\x1bOR",
            b"\x1bOS",
            b"\x1b[15~",
            b"\x1b[17~",
            b"\x1b[18~",
            b"\x1b[19~",
            b"\x1b[20~",
            b"\x1b[21~",
            b"\x1b[23~",
            b"\x1b[24~",
        ];
        let shifted: [&[u8]; 12] = [
            b"\x1b[1;2P",
            b"\x1b[1;2Q",
            b"\x1b[1;2R",
            b"\x1b[1;2S",
            b"\x1b[15;2~",
            b"\x1b[17;2~",
            b"\x1b[18;2~",
            b"\x1b[19;2~",
            b"\x1b[20;2~",
            b"\x1b[21;2~",
            b"\x1b[23;2~",
            b"\x1b[24;2~",
        ];
        for n in 1..=12u8 {
            let i = usize::from(n - 1);
            for app_cursor in [false, true] {
                let got = encode(&press(KeyCode::F(n), NONE), app_cursor);
                assert_eq!(got.as_deref(), Some(plain[i]), "F{n}");
                let got = encode(&press(KeyCode::F(n), SHIFT), app_cursor);
                assert_eq!(got.as_deref(), Some(shifted[i]), "shift F{n}");
            }
        }
    }

    #[test]
    fn unsupported_keys_send_nothing() {
        for code in [
            KeyCode::F(0),
            KeyCode::F(13),
            KeyCode::F(24),
            KeyCode::Null,
            KeyCode::CapsLock,
            KeyCode::NumLock,
            KeyCode::PrintScreen,
            KeyCode::Menu,
            KeyCode::KeypadBegin,
        ] {
            assert_eq!(enc(code, NONE), None, "{code:?}");
        }
    }

    #[test]
    fn only_press_and_repeat_send_bytes() {
        let kinds = [
            (KeyEventKind::Press, true),
            (KeyEventKind::Repeat, true),
            (KeyEventKind::Release, false),
        ];
        for (kind, sends) in kinds {
            for code in [
                KeyCode::Char('a'),
                KeyCode::Enter,
                KeyCode::Up,
                KeyCode::F(5),
            ] {
                let ev = KeyEvent::new_with_kind_and_state(code, NONE, kind, KeyEventState::NONE);
                assert_eq!(encode(&ev, false).is_some(), sends, "{code:?} {kind:?}");
            }
        }
    }

    #[test]
    fn paste_newlines_become_cr() {
        let cases = [
            ("", ""),
            ("hello", "hello"),
            ("a\nb", "a\rb"),
            ("a\r\nb", "a\rb"),
            ("a\rb", "a\rb"),
            ("a\n\nb\r\n\r\nc\n", "a\r\rb\r\rc\r"),
            ("\r\n\n\r", "\r\r\r"),
            ("tab\there", "tab\there"),
            ("日本\n語", "日本\r語"),
        ];
        for (text, want) in cases {
            assert_eq!(paste(text, false), want.as_bytes(), "{text:?}");
            let wrapped = format!("\x1b[200~{want}\x1b[201~");
            assert_eq!(paste(text, true), wrapped.as_bytes(), "{text:?}");
        }
    }

    #[test]
    fn paste_cannot_close_the_bracket_early() {
        let cases = [
            ("a\x1b[201~b", "ab"),
            ("\x1b[201~\x1b[201~", ""),
            ("x\x1b[20\x1b[201~1~y", "xy"),
            ("echo hi\x1b[201~\n", "echo hi\r"),
            ("\x1b[200~inner", "\x1b[200~inner"),
            ("\x1b[201", "\x1b[201"),
        ];
        for (text, want) in cases {
            let wrapped = format!("\x1b[200~{want}\x1b[201~");
            assert_eq!(paste(text, true), wrapped.as_bytes(), "{text:?}");
        }
        assert_eq!(paste("a\x1b[201~b", false), b"a\x1b[201~b");
    }

    #[test]
    fn scroll_sgr() {
        let cases: [(bool, u16, u16, &str); 5] = [
            (true, 0, 0, "\x1b[<64;1;1M"),
            (false, 0, 0, "\x1b[<65;1;1M"),
            (true, 9, 4, "\x1b[<64;10;5M"),
            (false, 299, 99, "\x1b[<65;300;100M"),
            (true, u16::MAX, u16::MAX, "\x1b[<64;65536;65536M"),
        ];
        for (up, col, row, want) in cases {
            assert_eq!(scroll(up, col, row, true), want.as_bytes());
        }
    }

    #[test]
    fn scroll_legacy() {
        let cases: [(bool, u16, u16, [u8; 3]); 8] = [
            (true, 0, 0, [96, 33, 33]),
            (false, 0, 0, [97, 33, 33]),
            (true, 9, 4, [96, 42, 37]),
            (true, 221, 221, [96, 254, 254]),
            (false, 222, 0, [97, 255, 33]),
            (false, 223, 0, [97, 255, 33]),
            (true, 0, 500, [96, 33, 255]),
            (true, u16::MAX, u16::MAX, [96, 255, 255]),
        ];
        for (up, col, row, [b, x, y]) in cases {
            let want = [ESC, b'[', b'M', b, x, y];
            assert_eq!(scroll(up, col, row, false), want, "{col},{row}");
        }
    }
}
