use std::time::SystemTime;

use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::sessions::{self, Session};
use kennel::state::TabSpec;
use kennel::term::Activity;
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Confirm, Input, Mode, NewTab, Picker};
use crate::render;
use crate::tab::{Status, Tab};
use crate::theme::{self, accent, danger, fit, muted, ok, short_path, strong, text, warn};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const NAME_X: u16 = 4;
const LIST_TOP: u16 = 3;
// Name, path, and a blank row before the next tab.
const ENTRY_ROWS: u16 = 3;

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    if app.too_small() {
        let msg = "terminal too small";
        let y = area.height / 2;
        let x = area.width.saturating_sub(msg.width() as u16) / 2;
        frame
            .buffer_mut()
            .set_stringn(x, y, msg, area.width as usize, muted());
        return;
    }
    let pane = app.pane();
    if app.sidebar_visible() {
        let side = app.sidebar_width();
        sidebar(frame, app, Rect::new(0, 0, side, area.height));
        let buf = frame.buffer_mut();
        for y in 0..area.height {
            buf.set_string(side, y, "│", muted());
        }
    }
    pane_view(frame, app, pane);
    if !app.sidebar_visible() {
        floating_toast(frame, app);
    }
    if matches!(
        app.mode,
        Mode::NewTab(_) | Mode::Picker(_) | Mode::Confirm(_) | Mode::Help
    ) {
        dim(frame.buffer_mut());
    }
    match &app.mode {
        Mode::NewTab(dialog) => new_tab(frame, dialog),
        Mode::Picker(picker) => picker_view(frame, app, picker),
        Mode::Confirm(confirm) => confirm_view(frame, app, confirm),
        Mode::Help => help(frame),
        Mode::Normal | Mode::Rename(_) => {}
    }
}

// Everything behind an open dialog fades back, so the dialog reads as in front.
fn dim(buf: &mut Buffer) {
    for cell in &mut buf.content {
        cell.modifier.insert(Modifier::DIM);
        cell.modifier.remove(Modifier::BOLD);
    }
}

// Every write goes through here, so a layout that runs out of room on a small
// terminal loses text instead of panicking on an out-of-bounds cell.
fn put(buf: &mut Buffer, x: u16, y: u16, s: &str, max: u16, style: Style) -> u16 {
    let area = buf.area;
    if max == 0 || y >= area.bottom() || x >= area.right() {
        return x;
    }
    let max = max.min(area.right() - x);
    buf.set_stringn(x, y, s, usize::from(max), style).0
}

fn spinner(app: &App) -> &'static str {
    SPINNER[app.spin_frame() % SPINNER.len()]
}

struct SideLayout {
    entries: Vec<(u16, usize)>,
    above: usize,
    below: usize,
    toast_row: u16,
    footer: bool,
}

fn side_layout(app: &App, height: u16) -> SideLayout {
    let footer = height >= 20;
    let toast_row = if footer { height - 4 } else { height - 1 };
    let avail = toast_row.saturating_sub(LIST_TOP + 1);
    let n = app.tabs.len();
    let step = usize::from(ENTRY_ROWS);
    // The last entry needs no gap row after it.
    let needs = |k: usize| (k * step).saturating_sub(1);
    let (start, count, overflow) = if needs(n) <= usize::from(avail) {
        (0, n, false)
    } else {
        // Two rows go to the "more" cues above and below the list.
        let count = ((usize::from(avail).saturating_sub(2) + 1) / step).max(1);
        let start = if app.active < count {
            0
        } else {
            app.active + 1 - count
        };
        (start.min(n - count), count, true)
    };
    let first = LIST_TOP + u16::from(overflow);
    let entries = (start..start + count)
        .map(|i| (first + ENTRY_ROWS * (i - start) as u16, i))
        .collect();
    SideLayout {
        entries,
        above: start,
        below: n - start - count,
        toast_row,
        footer,
    }
}

pub fn tab_at(app: &App, row: u16) -> Option<usize> {
    side_layout(app, app.size.1)
        .entries
        .into_iter()
        .find(|&(y, _)| row == y || row == y + 1)
        .map(|(_, i)| i)
}

fn sidebar(frame: &mut Frame, app: &App, area: Rect) {
    let layout = side_layout(app, area.height);
    let inner = area.width - 2;
    let buf = frame.buffer_mut();

    put(buf, 2, 1, "kennel", inner, accent());
    if !app.tabs.is_empty() {
        let count = format!("{}/{}", app.running_count(), app.tabs.len());
        let x = area.width - 2 - count.width() as u16;
        put(buf, x, 1, &count, 8, muted());
    }

    let mut cursor = None;
    for &(y, i) in &layout.entries {
        let tab = &app.tabs[i];
        let active = i == app.active;
        if active {
            put(buf, 0, y, "▌", 1, accent());
            put(buf, 0, y + 1, "▌", 1, accent());
        }
        let (dot, style) = status_dot(app, tab);
        put(buf, 2, y, dot, 1, style);
        let mark_x = area.width - 3;
        put(
            buf,
            mark_x,
            y,
            mark(&tab.spec),
            1,
            if active { text() } else { muted() },
        );
        let name_w = mark_x - 1 - NAME_X;
        match (&app.mode, active) {
            (Mode::Rename(input), true) => {
                cursor = Some(input_line(buf, NAME_X, y, name_w, input, strong()));
            }
            _ => {
                let style = if active || tab.unseen {
                    strong()
                } else {
                    text()
                };
                put(
                    buf,
                    NAME_X,
                    y,
                    &fit(&tab.name(), name_w.into()),
                    name_w,
                    style,
                );
            }
        }
        let path_w = area.width - 1 - NAME_X;
        let path = short_path(&tab.spec.cwd, &app.home, path_w.into());
        put(buf, NAME_X, y + 1, &path, path_w, muted());
    }
    if layout.above > 0 {
        put(
            buf,
            NAME_X,
            LIST_TOP,
            &format!("↑ {} more", layout.above),
            inner,
            muted(),
        );
    }
    if layout.below > 0 {
        let y = layout.entries.last().map_or(LIST_TOP, |&(y, _)| y + 2);
        put(
            buf,
            NAME_X,
            y,
            &format!("↓ {} more", layout.below),
            inner,
            muted(),
        );
    }

    if let Some(toast) = &app.toast {
        let style = if toast.error { danger() } else { muted() };
        put(
            buf,
            2,
            layout.toast_row,
            &fit(&toast.text, inner.into()),
            inner,
            style,
        );
    }
    if layout.footer {
        let h = area.height;
        // Two fixed columns so the second pair lines up on both rows.
        for (y, pairs) in [
            (h - 2, [("alt+n", "new"), ("alt+g", "open")]),
            (h - 1, [("alt+/", "keys"), ("alt+q", "quit")]),
        ] {
            hints(buf, 2, y, &pairs[..1], 11);
            hints(buf, 14, y, &pairs[1..], inner.saturating_sub(12));
        }
    }
    if let Some(pos) = cursor {
        frame.set_cursor_position(pos);
    }
}

fn status_dot(app: &App, tab: &Tab) -> (&'static str, Style) {
    match &tab.status {
        Status::Running(_) => match tab.activity {
            Activity::Working => (spinner(app), ok()),
            Activity::Blocked => ("●", warn()),
            Activity::Idle => ("●", ok()),
        },
        Status::Sleeping => ("○", muted()),
        Status::Exited(..) | Status::Failed(_) => ("✕", danger()),
    }
}

fn hints(buf: &mut Buffer, x: u16, y: u16, pairs: &[(&str, &str)], max: u16) {
    let end = x + max;
    let mut x = x;
    for (i, (key, label)) in pairs.iter().enumerate() {
        if i > 0 {
            x += 2;
        }
        x = put(buf, x, y, key, end.saturating_sub(x), text());
        x = put(buf, x + 1, y, label, end.saturating_sub(x + 1), muted());
    }
}

fn input_line(buf: &mut Buffer, x: u16, y: u16, w: u16, input: &Input, style: Style) -> (u16, u16) {
    let width = |c: char| unicode_width::UnicodeWidthChar::width(c).unwrap_or(0) as u16;
    let before_w: u16 = input.text.chars().take(input.cursor).map(width).sum();
    // Keep the cursor in view by dropping text from the left when it overflows.
    let skip = before_w.saturating_sub(w.saturating_sub(1));
    let mut shown = String::new();
    let mut start = None;
    let mut col = 0;
    for c in input.text.chars() {
        if col >= skip {
            start.get_or_insert(col);
            shown.push(c);
        }
        col += width(c);
    }
    put(buf, x, y, &fit(&shown, w.into()), w, style);
    // A wide char cut at the left edge shifts the text by its full width.
    (x + before_w - start.unwrap_or(before_w).min(before_w), y)
}

fn pane_view(frame: &mut Frame, app: &App, pane: Rect) {
    let Some(tab) = app.tab() else {
        empty_state(frame.buffer_mut(), pane);
        return;
    };
    match &tab.status {
        Status::Running(proc) if proc.started => {
            render::screen(&proc.screen, pane, frame.buffer_mut());
            let back = proc.screen.scrolled();
            if back > 0 {
                let badge = format!(" ↑ {back} ");
                let x = pane.right().saturating_sub(badge.width() as u16 + 1);
                put(frame.buffer_mut(), x, pane.y, &badge, pane.width, muted());
            } else if matches!(app.mode, Mode::Normal)
                && let Some((cx, cy)) = proc.screen.cursor()
            {
                frame.set_cursor_position((pane.x + cx, pane.y + cy));
            }
        }
        Status::Running(_) => {
            let line = format!("{}  starting {}", spinner(app), tab.spec.label());
            let y = pane.y + pane.height / 2;
            let x = pane.x + pane.width.saturating_sub(line.width() as u16) / 2;
            put(frame.buffer_mut(), x, y, &line, pane.width, muted());
        }
        _ => card(frame.buffer_mut(), app, tab, pane),
    }
}

// A custom agent's tab (see kennel::agents) gets one plain mark here; the
// desktop app draws each agent's own.
fn mark(spec: &TabSpec) -> &'static str {
    match spec.agent {
        Some(_) => "*",
        None => spec.provider.mark(),
    }
}

fn empty_state(buf: &mut Buffer, pane: Rect) {
    let lines: [(&str, &str); 2] = [("alt+n", "new tab"), ("alt+g", "open a session")];
    let tagline = "your agent sessions, one keystroke away";
    let w = tagline.width() as u16;
    let x = pane.x + pane.width.saturating_sub(w) / 2;
    let y = pane.y + pane.height.saturating_sub(5) / 2;
    put(buf, x, y, "kennel", pane.width, accent());
    put(buf, x, y + 1, tagline, pane.width, muted());
    for (i, (key, label)) in lines.iter().enumerate() {
        let row = y + 3 + i as u16;
        put(buf, x, row, key, pane.width, text());
        put(
            buf,
            x + 7,
            row,
            label,
            pane.width.saturating_sub(7),
            muted(),
        );
    }
}

fn card(buf: &mut Buffer, app: &App, tab: &Tab, pane: Rect) {
    let w = if pane.width < 24 {
        pane.width
    } else {
        pane.width.saturating_sub(8).min(64)
    };
    let x = pane.x + pane.width.saturating_sub(w) / 2;
    let width = usize::from(w);
    let provider = format!("{} {}", mark(&tab.spec), tab.spec.label());
    let mut rows: Vec<(String, Style)> = vec![
        (fit(&tab.name(), width), strong()),
        (fit(&tilde(&tab.spec.cwd, &app.home), width), muted()),
        (provider, muted()),
        (String::new(), text()),
    ];
    let hint = match &tab.status {
        Status::Exited(code, last) => {
            rows.push((format!("exited with code {code}"), danger()));
            rows.extend(last.iter().map(|l| (fit(l, width), muted())));
            rows.push((String::new(), text()));
            "resume"
        }
        Status::Failed(msg) => {
            rows.extend(theme::wrap(msg, width).into_iter().map(|l| (l, danger())));
            rows.push((String::new(), text()));
            "try again"
        }
        _ => "wake",
    };
    rows.truncate(usize::from(pane.height.saturating_sub(1)));
    let h = rows.len() as u16 + 1;
    let y = pane.y + pane.height.saturating_sub(h) / 2;
    for (i, (line, style)) in rows.iter().enumerate() {
        put(buf, x, y + i as u16, line, w, *style);
    }
    let hx = put(buf, x, y + h - 1, "enter", w, accent());
    put(buf, hx + 2, y + h - 1, hint, w.saturating_sub(7), muted());
}

fn floating_toast(frame: &mut Frame, app: &App) {
    let Some(toast) = &app.toast else {
        return;
    };
    let area = frame.area();
    let w = area
        .width
        .saturating_sub(4)
        .min(toast.text.width() as u16 + 2);
    let rect = Rect::new(area.width - w - 1, area.height - 1, w, 1);
    Clear.render(rect, frame.buffer_mut());
    let style = if toast.error { danger() } else { muted() };
    put(
        frame.buffer_mut(),
        rect.x + 1,
        rect.y,
        &fit(&toast.text, (w - 2).into()),
        w - 2,
        style,
    );
}

fn dialog(frame: &mut Frame, w: u16, h: u16, title: &str, right: Option<Line>) -> Rect {
    let area = frame.area();
    let w = w.min(area.width.saturating_sub(4));
    let h = h.min(area.height.saturating_sub(2));
    let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
    let margin = Rect::new(
        rect.x.saturating_sub(2),
        rect.y.saturating_sub(1),
        (w + 4).min(area.width - rect.x.saturating_sub(2)),
        (h + 2).min(area.height - rect.y.saturating_sub(1)),
    );
    Clear.render(margin, frame.buffer_mut());
    let mut block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(muted())
        .title(Line::styled(format!(" {title} "), accent()));
    if let Some(right) = right {
        block = block.title(right.right_aligned());
    }
    let inner = block.inner(rect);
    block.render(rect, frame.buffer_mut());
    Rect::new(
        inner.x + 1,
        inner.y,
        inner.width.saturating_sub(2),
        inner.height,
    )
}

fn new_tab(frame: &mut Frame, dialog_state: &NewTab) {
    let area = dialog(frame, 64, 11, "new tab", None);
    let buf = frame.buffer_mut();
    let (x, w) = (area.x, area.width);
    put(buf, x, area.y + 1, "folder", w, accent());
    let cursor = input_line(buf, x, area.y + 2, w, &dialog_state.input, text());
    if let Some(err) = &dialog_state.error {
        put(buf, x, area.y + 3, err, w, danger());
    } else if !dialog_state.matches.is_empty() {
        let list = dialog_state.matches.join("  ");
        put(buf, x, area.y + 3, &fit(&list, w.into()), w, muted());
    }
    put(buf, x, area.y + 5, "run", w, muted());
    let mut cx = x;
    for p in Provider::ALL {
        let chosen = p == dialog_state.provider;
        let style = if chosen { strong() } else { muted() };
        if chosen {
            put(buf, cx, area.y + 6, "▌", 1, accent());
        }
        cx = put(buf, cx + 1, area.y + 6, p.mark(), 2, style);
        cx = put(buf, cx + 1, area.y + 6, p.label(), w, style) + 2;
    }
    let y = area.y + area.height - 1;
    let end = x + w;
    let mut hx = put(buf, x, y, "enter", w, accent());
    hx = put(
        buf,
        hx + 1,
        y,
        "create",
        end.saturating_sub(hx + 1),
        muted(),
    );
    hints(
        buf,
        hx + 2,
        y,
        &[("tab", "complete"), ("up/down", "pick"), ("esc", "cancel")],
        end.saturating_sub(hx + 2),
    );
    frame.set_cursor_position(cursor);
}

fn picker_view(frame: &mut Frame, app: &App, picker: &Picker) {
    let area = frame.area();
    let rows = app.rows(picker);
    let total = app.sessions.as_ref().map_or(0, Vec::len);
    let count = if picker.query.text.is_empty() {
        format!(" {total} ")
    } else {
        format!(" {} of {total} ", rows.len())
    };
    let right = if app.scanning {
        Line::from(vec![
            Span::styled(format!(" {}", spinner(app)), muted()),
            Span::styled(count, muted()),
        ])
    } else {
        Line::styled(count, muted())
    };
    let w = (area.width * 4 / 5).max(50);
    let h = (area.height * 3 / 4).max(12);
    let inner = dialog(frame, w, h, "open session", Some(right));
    let buf = frame.buffer_mut();
    let (x, w) = (inner.x, inner.width);

    put(buf, x, inner.y, "/", 1, muted());
    let cursor = if picker.query.text.is_empty() {
        put(
            buf,
            x + 2,
            inner.y,
            "search by title or folder",
            w - 2,
            muted(),
        );
        (x + 2, inner.y)
    } else {
        input_line(buf, x + 2, inner.y, w - 2, &picker.query, text())
    };
    picker_list(buf, app, picker, &rows, inner);
    frame.set_cursor_position(cursor);
}

fn picker_list(buf: &mut Buffer, app: &App, picker: &Picker, rows: &[&Session], inner: Rect) {
    let (x, w) = (inner.x, inner.width);
    let list_top = inner.y + 2;
    let detail_y = inner.bottom().saturating_sub(2);
    let list_h = detail_y.saturating_sub(list_top + 1);
    if app.sessions.is_none() {
        let line = format!("{}  reading sessions", spinner(app));
        put(buf, x, list_top, &line, w, muted());
        return;
    }
    if rows.is_empty() {
        let msg = if picker.query.text.is_empty() {
            "no claude or codex sessions found".to_string()
        } else {
            format!("no sessions match \"{}\"", picker.query.text)
        };
        put(buf, x, list_top, &fit(&msg, w.into()), w, text());
        if !picker.query.text.is_empty() {
            hints(buf, x, list_top + 1, &[("esc", "clear")], w);
        }
        return;
    }

    let selected = picker.selected.min(rows.len() - 1);
    let visible = usize::from(list_h).max(1);
    let start = selected.saturating_sub(visible - 1);
    let now = SystemTime::now();
    let path_w = (w / 3).min(32);
    for (row, session) in rows.iter().enumerate().skip(start).take(visible) {
        let y = list_top + (row - start) as u16;
        let chosen = row == selected;
        if chosen {
            put(buf, x - 1, y, "▌", 1, accent());
        }
        put(
            buf,
            x + 1,
            y,
            session.provider.mark(),
            1,
            if chosen { text() } else { muted() },
        );
        let age = theme::age(session.modified, now);
        let age_x = x + w - 3;
        put(buf, age_x + 3 - age.width() as u16, y, &age, 3, muted());
        // The tag column is always reserved so paths line up whether or not a row has one.
        let tag_x = age_x - 5;
        let tag = if app.is_open(session) {
            Some(("open", muted()))
        } else if session.is_live() {
            Some(("live", warn()))
        } else {
            None
        };
        if let Some((label, style)) = tag {
            put(buf, tag_x, y, label, 4, style);
        }
        let path_x = tag_x - 1 - path_w;
        let path = short_path(&session.cwd, &app.home, (path_w - 1).into());
        put(buf, path_x, y, &path, path_w - 1, muted());
        let title_w = path_x.saturating_sub(x + 4);
        let style = if chosen { strong() } else { text() };
        put(
            buf,
            x + 3,
            y,
            &fit(app.label(session), title_w.into()),
            title_w,
            style,
        );
    }

    let session = rows[selected];
    let full = tilde(&session.cwd, &app.home);
    put(
        buf,
        x,
        detail_y,
        &fit(app.label(session), w.into()),
        w,
        strong(),
    );
    put(buf, x, detail_y + 1, &fit(&full, w.into()), w, muted());
}

fn confirm_view(frame: &mut Frame, app: &App, confirm: &Confirm) {
    let (title, body, yes, no, danger_yes) = match confirm {
        Confirm::Close(id) => {
            let name = app
                .tabs
                .iter()
                .find(|t| t.id == *id)
                .map(Tab::name)
                .unwrap_or_default();
            (
                format!("close \"{}\"?", fit(&name, 30)),
                "the session stays on disk. reopen it any time with alt+g.".to_string(),
                "close tab",
                "keep it",
                true,
            )
        }
        Confirm::Quit => {
            let n = app.running_count();
            let tabs = if n == 1 { "1 tab is" } else { "tabs are" };
            let lead = if n == 1 {
                String::new()
            } else {
                format!("{n} ")
            };
            (
                "quit kennel?".to_string(),
                format!("{lead}{tabs} running. they stop now and come back asleep next time."),
                "quit",
                "stay",
                true,
            )
        }
        Confirm::OpenLive(s) => (
            format!("open \"{}\"?", fit(&s.title, 30)),
            format!(
                "this session was active in the last {} minutes, probably in another terminal. two copies writing one session can corrupt it.",
                sessions::LIVE.as_secs() / 60
            ),
            "open anyway",
            "cancel",
            false,
        ),
    };
    // Wrap for the width the dialog will really get, which is less on a narrow terminal.
    let w = 56.min(frame.area().width.saturating_sub(4));
    let lines = theme::wrap(&body, usize::from(w.saturating_sub(4)).max(8));
    let area = dialog(frame, w, lines.len() as u16 + 6, "confirm", None);
    let buf = frame.buffer_mut();
    put(buf, area.x, area.y + 1, &title, area.width, strong());
    for (i, line) in lines.iter().enumerate() {
        put(
            buf,
            area.x,
            area.y + 2 + i as u16,
            line,
            area.width,
            muted(),
        );
    }
    let y = area.y + area.height - 1;
    let key_style = if danger_yes {
        danger().add_modifier(ratatui::style::Modifier::BOLD)
    } else {
        accent()
    };
    let mut x = put(buf, area.x, y, "y", 1, key_style);
    x = put(buf, x + 1, y, yes, area.width, text());
    x = put(buf, x + 3, y, "n", 1, text());
    put(buf, x + 1, y, no, area.width, muted());
}

fn help(frame: &mut Frame) {
    let rows: [(&str, &str); 12] = [
        ("alt+n", "new tab"),
        ("alt+g", "open a session"),
        ("alt+j  alt+k", "next and previous tab"),
        ("alt+J  alt+K", "move the tab down and up"),
        ("alt+e", "rename the tab"),
        ("alt+z", "sleep the tab"),
        ("alt+w", "close the tab"),
        ("alt+s", "show or hide the sidebar"),
        ("shift+pgup", "scroll back"),
        ("enter", "wake a sleeping tab"),
        ("alt+/", "this list"),
        ("alt+q", "quit"),
    ];
    let area = dialog(frame, 52, rows.len() as u16 + 5, "keys", None);
    let buf = frame.buffer_mut();
    let fits = usize::from(area.height.saturating_sub(3));
    for (i, (key, action)) in rows.iter().take(fits).enumerate() {
        let y = area.y + 1 + i as u16;
        put(buf, area.x, y, key, 14, text());
        put(
            buf,
            area.x + 15,
            y,
            action,
            area.width.saturating_sub(15),
            muted(),
        );
    }
    let y = area.y + area.height - 1;
    put(
        buf,
        area.x,
        y,
        "shift+drag selects text",
        area.width,
        muted(),
    );
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc::sync_channel;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use kennel::state::TabSpec;
    use kennel::term::{Colors, Rgb};

    use super::*;

    // The TempDir must outlive the App, or the state dir vanishes under it.
    fn app(tabs: usize, size: (u16, u16)) -> (App, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let (tx, _rx) = sync_channel(16);
        let colors = Colors {
            fg: Rgb {
                r: 200,
                g: 200,
                b: 200,
            },
            bg: Rgb {
                r: 20,
                g: 20,
                b: 20,
            },
        };
        let mut app = App::new(dir.clone(), "/home/me".into(), dir, colors, size, tx);
        for i in 0..tabs {
            let spec = TabSpec {
                name: Some(format!("tab {i}")),
                cwd: PathBuf::from(format!("/home/me/Coding/project-{i}")),
                provider: Provider::Shell,
                session: None,
                folder: None,
                above: None,
                agent: None,
                note: None,
                pinned: false,
                screen: None,
                brake: None,
            };
            app.tabs.push(Tab::new(100 + i as u64, spec));
        }
        (app, tmp)
    }

    fn screen(app: &App) -> Vec<String> {
        let mut term = Terminal::new(TestBackend::new(app.size.0, app.size.1)).unwrap();
        term.draw(|f| draw(f, app)).unwrap();
        let buf = term.backend().buffer().clone();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn sidebar_entries_share_edges() {
        let (mut a, _tmp) = app(3, (100, 30));
        a.active = 1;
        let lines = screen(&a);
        assert!(lines[1].starts_with("  kennel"));
        assert!(lines[1].contains("0/3"));
        assert!(lines[3].starts_with("  ○ tab 0"));
        assert!(lines[4].starts_with("    ~/Coding/project-0"));
        assert!(lines[6].starts_with("▌ ○ tab 1"));
        assert!(lines[7].starts_with("▌   ~/Coding/project-1"));
        assert!(lines[28].contains("alt+n new"));
        assert_eq!(lines[3].chars().nth(26), Some('│'));
    }

    #[test]
    fn overflowing_list_keeps_active_visible() {
        let (mut a, _tmp) = app(12, (100, 24));
        a.active = 11;
        let lines = screen(&a);
        assert!(lines.iter().any(|l| l.contains("↑ ") && l.contains("more")));
        assert!(lines.iter().any(|l| l.starts_with("▌ ○ tab 11")));
        assert_eq!(tab_at(&a, 3), None);
        let row = lines
            .iter()
            .position(|l| l.starts_with("▌ ○ tab 11"))
            .unwrap() as u16;
        assert_eq!(tab_at(&a, row), Some(11));
        assert_eq!(tab_at(&a, row + 1), Some(11));
    }

    #[test]
    fn small_and_narrow_terminals() {
        let (tiny, _a) = app(2, (39, 20));
        assert!(
            screen(&tiny)
                .iter()
                .any(|l| l.contains("terminal too small"))
        );
        let (narrow, _b) = app(2, (60, 15));
        assert!(!narrow.sidebar_visible());
        assert!(screen(&narrow).iter().any(|l| l.contains("tab 0")));
    }

    // Both used to panic with "index outside of buffer".
    #[test]
    fn overlays_fit_the_smallest_terminals() {
        for size in [(40, 10), (41, 11), (60, 12), (60, 14), (70, 20)] {
            let (mut a, _tmp) = app(3, size);
            a.mode = Mode::Help;
            screen(&a);
            a.mode = Mode::Confirm(Confirm::Quit);
            screen(&a);
            a.mode = Mode::Normal;
            a.tabs[0].status = Status::Failed(
                "folder not found: ~/a/very/long/path. close this tab with alt+w.".into(),
            );
            a.active = 0;
            a.toggle_sidebar();
            screen(&a);
        }
    }

    #[test]
    fn empty_state_points_forward() {
        let (empty, _tmp) = app(0, (100, 30));
        let lines = screen(&empty);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("your agent sessions, one keystroke away"))
        );
        assert!(lines.iter().any(|l| l.contains("alt+n  new tab")));
    }
}
