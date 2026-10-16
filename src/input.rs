use crossterm::event::{
    Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};

use crate::app::{self, App, Confirm, Input, Mode, NewTab, Picker};
use crate::keys;
use crate::provider::Provider;
use crate::tab::expand_home;
use crate::term::Mouse;
use crate::ui;

const WHEEL_LINES: i32 = 3;

enum Action {
    New,
    Open,
    Rename,
    Next,
    Prev,
    MoveDown,
    MoveUp,
    Sleep,
    Close,
    Sidebar,
    Help,
    Quit,
}

pub fn handle(app: &mut App, event: TermEvent) {
    match event {
        TermEvent::Key(key) if key.kind != KeyEventKind::Release => key_event(app, key),
        TermEvent::Paste(text) => paste(app, &text),
        TermEvent::Mouse(m) => mouse(app, m),
        TermEvent::Resize(w, h) => app.resize(w, h),
        TermEvent::FocusGained => app.send_focus(true),
        TermEvent::FocusLost => app.send_focus(false),
        _ => {}
    }
}

fn shortcut(key: &KeyEvent) -> Option<Action> {
    let m = key.modifiers;
    if !m.contains(KeyModifiers::ALT) || m.contains(KeyModifiers::CONTROL) {
        return None;
    }
    let KeyCode::Char(c) = key.code else {
        return None;
    };
    let shift = m.contains(KeyModifiers::SHIFT) || c.is_ascii_uppercase();
    Some(match (c.to_ascii_lowercase(), shift) {
        ('n', false) => Action::New,
        ('g', false) => Action::Open,
        ('e', false) => Action::Rename,
        ('j', false) => Action::Next,
        ('k', false) => Action::Prev,
        ('j', true) => Action::MoveDown,
        ('k', true) => Action::MoveUp,
        ('z', false) => Action::Sleep,
        ('w', false) => Action::Close,
        ('s', false) => Action::Sidebar,
        ('/' | '?', _) => Action::Help,
        ('q', false) => Action::Quit,
        _ => return None,
    })
}

fn key_event(app: &mut App, key: KeyEvent) {
    app.touch();
    let mode = std::mem::replace(&mut app.mode, Mode::Normal);
    app.mode = match mode {
        Mode::Normal => {
            normal(app, key);
            return;
        }
        Mode::Rename(input) => rename(app, input, key),
        Mode::NewTab(dialog) => new_tab(app, dialog, key),
        Mode::Picker(picker) => picker_key(app, picker, key),
        Mode::Confirm(confirm) => confirm_key(app, confirm, key),
        Mode::Help => Mode::Normal,
    };
}

fn normal(app: &mut App, key: KeyEvent) {
    if let Some(action) = shortcut(&key) {
        act(app, action);
        return;
    }
    let Some(tab) = app.tab_mut() else {
        return;
    };
    let Some(proc) = tab.proc_mut() else {
        if key.code == KeyCode::Enter {
            app.wake(app.active);
        }
        return;
    };
    let modes = proc.screen.modes();
    let page = i32::from(proc.screen.size().1.saturating_sub(1)).max(1);
    if key.modifiers.contains(KeyModifiers::SHIFT) && !modes.alt_screen {
        match key.code {
            KeyCode::PageUp => return proc.screen.scroll(page),
            KeyCode::PageDown => return proc.screen.scroll(-page),
            _ => {}
        }
    }
    if let Some(bytes) = keys::encode(&key, modes.app_cursor) {
        proc.screen.scroll_to_bottom();
        proc.send(bytes);
    }
}

fn act(app: &mut App, action: Action) {
    match action {
        Action::New => {
            let start = app::tilde(&app.default_dir, &app.home);
            app.mode = Mode::NewTab(NewTab {
                input: Input::new(&start),
                provider: Provider::Claude,
                error: None,
                matches: Vec::new(),
            });
        }
        Action::Open => {
            let mut picker = Picker::default();
            app.refilter(&mut picker, false);
            app.mode = Mode::Picker(picker);
            app.scan();
        }
        Action::Rename => {
            if let Some(tab) = app.tab() {
                app.mode = Mode::Rename(Input::new(&tab.name()));
            }
        }
        Action::Next => app.cycle(1),
        Action::Prev => app.cycle(-1),
        Action::MoveDown => app.move_tab(1),
        Action::MoveUp => app.move_tab(-1),
        Action::Sleep => app.sleep(),
        Action::Close => {
            if let Some(tab) = app.tab() {
                if tab.running() {
                    app.mode = Mode::Confirm(Confirm::Close(tab.id));
                } else {
                    app.close(tab.id);
                }
            }
        }
        Action::Sidebar => app.toggle_sidebar(),
        Action::Help => app.mode = Mode::Help,
        Action::Quit => {
            if app.running_count() > 0 {
                app.mode = Mode::Confirm(Confirm::Quit);
            } else {
                app.quit = true;
            }
        }
    }
}

fn edit(input: &mut Input, key: &KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    match key.code {
        KeyCode::Char('a') if ctrl => input.home(),
        KeyCode::Char('e') if ctrl => input.end(),
        KeyCode::Char('u') if ctrl => input.clear(),
        KeyCode::Char('w') if ctrl => input.delete_word(),
        KeyCode::Backspace if alt || ctrl => input.delete_word(),
        KeyCode::Char(c) if !ctrl && !alt => input.insert(c.encode_utf8(&mut [0; 4])),
        KeyCode::Backspace => input.backspace(),
        KeyCode::Delete => input.delete(),
        KeyCode::Left => input.left(),
        KeyCode::Right => input.right(),
        KeyCode::Home => input.home(),
        KeyCode::End => input.end(),
        _ => return false,
    }
    true
}

fn rename(app: &mut App, mut input: Input, key: KeyEvent) -> Mode {
    match key.code {
        KeyCode::Esc => Mode::Normal,
        KeyCode::Enter => {
            app.rename(&input.text);
            Mode::Normal
        }
        _ => {
            edit(&mut input, &key);
            Mode::Rename(input)
        }
    }
}

fn new_tab(app: &mut App, mut dialog: NewTab, key: KeyEvent) -> Mode {
    match key.code {
        KeyCode::Esc => return Mode::Normal,
        KeyCode::Enter => {
            let path = expand_home(dialog.input.text.trim(), &app.home);
            if path.is_dir() {
                let path = path.canonicalize().unwrap_or(path);
                app.create(path, dialog.provider);
                return Mode::Normal;
            }
            dialog.error = Some("folder not found".into());
        }
        KeyCode::Tab => {
            let (completed, matches) = app::complete_dir(&dialog.input.text, &app.home);
            if let Some(text) = completed {
                dialog.input = Input::new(&text);
            }
            dialog.matches = matches;
            dialog.error = None;
        }
        KeyCode::Up | KeyCode::BackTab => dialog.provider = dialog.provider.prev(),
        KeyCode::Down => dialog.provider = dialog.provider.next(),
        _ => {
            if edit(&mut dialog.input, &key) {
                dialog.error = None;
                dialog.matches.clear();
            }
        }
    }
    Mode::NewTab(dialog)
}

fn picker_key(app: &mut App, mut picker: Picker, key: KeyEvent) -> Mode {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let last = picker.matches.len().saturating_sub(1);
    match key.code {
        KeyCode::Esc if picker.query.text.is_empty() => return Mode::Normal,
        KeyCode::Esc => {
            picker.query.clear();
            app.refilter(&mut picker, false);
        }
        KeyCode::Up => picker.selected = picker.selected.saturating_sub(1),
        KeyCode::Char('p' | 'k') if ctrl => picker.selected = picker.selected.saturating_sub(1),
        KeyCode::Down => picker.selected = (picker.selected + 1).min(last),
        KeyCode::Char('n' | 'j') if ctrl => picker.selected = (picker.selected + 1).min(last),
        KeyCode::PageUp => picker.selected = picker.selected.saturating_sub(10),
        KeyCode::PageDown => picker.selected = (picker.selected + 10).min(last),
        KeyCode::Enter => {
            let Some(session) = app.picked(&picker).cloned() else {
                return Mode::Picker(picker);
            };
            if !app.is_open(&session) && app::is_live(&session) {
                return Mode::Confirm(Confirm::OpenLive(session));
            }
            app.open(&session);
            return Mode::Normal;
        }
        _ => {
            if edit(&mut picker.query, &key) {
                app.refilter(&mut picker, false);
            }
        }
    }
    Mode::Picker(picker)
}

fn confirm_key(app: &mut App, confirm: Confirm, key: KeyEvent) -> Mode {
    match key.code {
        KeyCode::Char('y' | 'Y') => {
            match confirm {
                Confirm::Close(id) => app.close(id),
                Confirm::Quit => app.quit = true,
                Confirm::OpenLive(session) => app.open(&session),
            }
            Mode::Normal
        }
        KeyCode::Char('n' | 'N') | KeyCode::Esc => Mode::Normal,
        _ => Mode::Confirm(confirm),
    }
}

fn paste(app: &mut App, text: &str) {
    app.touch();
    let line = text.replace(['\r', '\n'], " ");
    if let Mode::Picker(mut picker) = std::mem::replace(&mut app.mode, Mode::Normal) {
        picker.query.insert(&line);
        app.refilter(&mut picker, false);
        app.mode = Mode::Picker(picker);
        return;
    }
    match &mut app.mode {
        Mode::Rename(input) => input.insert(&line),
        Mode::NewTab(dialog) => dialog.input.insert(line.trim()),
        Mode::Normal => {
            if let Some(proc) = app.tab_mut().and_then(|t| t.proc_mut()) {
                let bracketed = proc.screen.modes().bracketed_paste;
                proc.screen.scroll_to_bottom();
                proc.send(keys::paste(text, bracketed));
            }
        }
        _ => {}
    }
}

fn mouse(app: &mut App, m: MouseEvent) {
    if !matches!(app.mode, Mode::Normal) {
        return;
    }
    let pane = app.pane();
    if m.column < pane.x {
        if let MouseEventKind::Down(MouseButton::Left) = m.kind
            && let Some(index) = ui::tab_at(app, m.row)
        {
            app.focus(index);
        }
        return;
    }
    let (col, row) = (m.column - pane.x, m.row.saturating_sub(pane.y));
    let Some(proc) = app.tab_mut().and_then(|t| t.proc_mut()) else {
        return;
    };
    let modes = proc.screen.modes();
    let wheel = match m.kind {
        MouseEventKind::ScrollUp => Some(true),
        MouseEventKind::ScrollDown => Some(false),
        _ => None,
    };
    if let Some(up) = wheel {
        if modes.mouse != Mouse::Off {
            proc.send(keys::scroll(up, col, row, modes.sgr_mouse));
        } else if modes.alt_screen && modes.alt_scroll {
            let arrow: &[u8] = match (up, modes.app_cursor) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            proc.send(arrow.repeat(WHEEL_LINES as usize));
        } else {
            proc.screen
                .scroll(if up { WHEEL_LINES } else { -WHEEL_LINES });
        }
        app.touch();
        return;
    }
    if modes.mouse != Mouse::Off
        && modes.sgr_mouse
        && let Some(bytes) = sgr_report(&m, modes.mouse, col, row)
    {
        proc.send(bytes);
    }
}

fn sgr_report(m: &MouseEvent, mode: Mouse, col: u16, row: u16) -> Option<Vec<u8>> {
    let button = |b: MouseButton| match b {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let (code, release) = match m.kind {
        MouseEventKind::Down(b) => (button(b), false),
        MouseEventKind::Up(b) => (button(b), true),
        MouseEventKind::Drag(b) if mode != Mouse::Click => (button(b) + 32, false),
        MouseEventKind::Moved if mode == Mouse::Motion => (35, false),
        _ => return None,
    };
    let mut code = code;
    if m.modifiers.contains(KeyModifiers::SHIFT) {
        code += 4;
    }
    if m.modifiers.contains(KeyModifiers::ALT) {
        code += 8;
    }
    if m.modifiers.contains(KeyModifiers::CONTROL) {
        code += 16;
    }
    let end = if release { 'm' } else { 'M' };
    Some(format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn shortcuts() {
        let alt = KeyModifiers::ALT;
        assert!(matches!(
            shortcut(&key(KeyCode::Char('n'), alt)),
            Some(Action::New)
        ));
        assert!(shortcut(&key(KeyCode::Char('n'), KeyModifiers::CONTROL | alt)).is_none());
        assert!(shortcut(&key(KeyCode::Char('n'), KeyModifiers::NONE)).is_none());
        // alt+p and alt+t belong to Claude, alt+r to codex.
        for c in ['p', 't', 'r', 'o', 'b', 'f'] {
            assert!(shortcut(&key(KeyCode::Char(c), alt)).is_none(), "alt+{c}");
        }
        assert!(matches!(
            shortcut(&key(KeyCode::Char('J'), alt)),
            Some(Action::MoveDown)
        ));
        assert!(matches!(
            shortcut(&key(KeyCode::Char('j'), alt | KeyModifiers::SHIFT)),
            Some(Action::MoveDown)
        ));
        assert!(matches!(
            shortcut(&key(KeyCode::Char('j'), alt)),
            Some(Action::Next)
        ));
        assert!(matches!(
            shortcut(&key(KeyCode::Char('?'), alt | KeyModifiers::SHIFT)),
            Some(Action::Help)
        ));
    }

    #[test]
    fn sgr_mouse_reports() {
        let ev = |kind, modifiers| MouseEvent {
            kind,
            column: 0,
            row: 0,
            modifiers,
        };
        let none = KeyModifiers::NONE;
        let down = ev(MouseEventKind::Down(MouseButton::Left), none);
        assert_eq!(
            sgr_report(&down, Mouse::Click, 4, 9).unwrap(),
            b"\x1b[<0;5;10M"
        );
        let up = ev(
            MouseEventKind::Up(MouseButton::Right),
            KeyModifiers::CONTROL,
        );
        assert_eq!(
            sgr_report(&up, Mouse::Click, 0, 0).unwrap(),
            b"\x1b[<18;1;1m"
        );
        let drag = ev(MouseEventKind::Drag(MouseButton::Left), none);
        assert_eq!(
            sgr_report(&drag, Mouse::Drag, 1, 1).unwrap(),
            b"\x1b[<32;2;2M"
        );
        assert!(sgr_report(&drag, Mouse::Click, 1, 1).is_none());
        let moved = ev(MouseEventKind::Moved, none);
        assert!(sgr_report(&moved, Mouse::Drag, 1, 1).is_none());
        assert_eq!(
            sgr_report(&moved, Mouse::Motion, 1, 1).unwrap(),
            b"\x1b[<35;2;2M"
        );
    }
}
