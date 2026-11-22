use std::time::{Duration, Instant};

use alacritty_terminal::index::{Column, Line, Point as GridPoint};
use alacritty_terminal::selection::SelectionType;
use gpui_kit::{
    Context, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollWheelEvent, Task, TouchPhase, Window,
};
use kennel::keys::{self, KeyCode, KeyEvent, KeyModifiers};
use kennel::term::Mouse;

use super::spots::{Click, Pressed};
use super::{Target, TerminalEvent, TerminalView, input};
use crate::platform::{self, clipboard};
use crate::ui::style::px;

// How often a drag held above or below the grid scrolls one more line.
const AUTOSCROLL_EVERY: Duration = Duration::from_millis(50);

// A wheel's glide through the scrollback takes a step a frame.
const GLIDE_EVERY: Duration = Duration::from_millis(16);

// The lines of a wheel's glide to scroll in the next step: about a third
// of what is left, at least one, so a notch of three goes one line at a
// time and a fast spin catches up quickly.
fn glide_step(left: i32) -> i32 {
    if left == 0 {
        return 0;
    }
    let n = ((left.abs() as f32) * 0.35).round().max(1.) as i32;
    n.min(left.abs()) * left.signum()
}

// How far the pointer may move between press and release for a click on a
// link to open it rather than start a selection.
const CLICK_SLOP: f32 = 4.;

// Added to a button code while it is held and moving.
const DRAG: u8 = 32;
// Motion with no button held.
const MOTION: u8 = 35;

// Adds up wheel and touchpad deltas until they make whole lines. Positive
// is up, towards older output.
#[derive(Default)]
pub struct Wheel {
    lines: f32,
}

impl Wheel {
    pub fn lines(&mut self, dy: Pixels, line_h: Pixels, phase: TouchPhase) -> i32 {
        if phase == TouchPhase::Started {
            self.lines = 0.;
        }
        self.lines += dy / line_h;
        let whole = self.lines.trunc();
        self.lines -= whole;
        whole as i32
    }
}

// A plain press on a link, which opens it if the button comes up where it
// went down.
pub struct LinkPress {
    target: Target,
    at: Point<Pixels>,
    // In a program that uses the mouse, the press it hasn't been sent yet,
    // as its button and report: it goes once the pointer drags, so the
    // program still gets its drag and never a click on a link.
    held_back: Option<(u8, Vec<u8>)>,
}

// What a move or a release does to a press on a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    // Still a click, as far as anyone can tell.
    Wait,
    Open,
    // A drag after all: a held-back press goes to the program now.
    HandOver,
    // The button came up somewhere kennel didn't see, so the program never
    // hears of the press or its release.
    Forget,
}

impl LinkPress {
    // `left`: whether the left button is still down.
    fn moved(&self, to: Point<Pixels>, left: bool) -> Next {
        match (&self.held_back, left) {
            (None, _) => Next::Wait,
            (Some(_), false) => Next::Forget,
            (Some(_), true) if stayed(self.at, to) => Next::Wait,
            (Some(_), true) => Next::HandOver,
        }
    }

    fn released(&self, to: Point<Pixels>) -> Next {
        if stayed(self.at, to) {
            Next::Open
        } else {
            Next::HandOver
        }
    }

    // Whether the program hasn't been sent the press yet, so it mustn't
    // get drag reports either: they would come with no press or release.
    fn holds_back(&self) -> bool {
        self.held_back.is_some()
    }
}

// What a plain left press does with the link hovering found under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlainPress {
    // Nothing to open: the press goes on as it would anywhere.
    Pass,
    // The selection starts as usual, and a release on the spot opens the
    // link instead.
    Watch,
    // The program that uses the mouse waits for the press; a release on
    // the spot opens the link and the program never hears of it.
    HoldBack,
}

// `on`: settings' "Open links with a plain click". A click that only
// brings the pane into focus opens nothing. A double click has opened the
// link with its first click by the time the second comes, which selects
// the word or goes to the program.
fn plain_press(on: bool, focused: bool, clicks: usize, on_link: bool, reports: bool) -> PlainPress {
    if !on || !focused || clicks != 1 || !on_link {
        PlainPress::Pass
    } else if reports {
        PlainPress::HoldBack
    } else {
        PlainPress::Watch
    }
}

// Whether the pointer stayed close enough to where it went down for the
// press to be a click rather than a drag.
fn stayed(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    let moved = (to.x - from.x).abs().max((to.y - from.y).abs());
    moved < px(CLICK_SLOP)
}

// A selection being dragged out with the left button.
pub struct Drag {
    at: Point<Pixels>,
    autoscroll: Option<(i32, Task<()>)>,
}

// The SGR report code for a button; the wheel has its own reports.
fn button_code(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(0),
        MouseButton::Middle => Some(1),
        MouseButton::Right => Some(2),
        MouseButton::Navigate(_) => None,
    }
}

fn report_mods(m: Modifiers) -> KeyModifiers {
    let mut mods = KeyModifiers::NONE;
    for (held, flag) in [
        (m.shift, KeyModifiers::SHIFT),
        (m.alt, KeyModifiers::ALT),
        (m.control, KeyModifiers::CONTROL),
    ] {
        if held {
            mods |= flag;
        }
    }
    mods
}

fn selection_type(click_count: usize) -> SelectionType {
    match click_count {
        0 | 1 => SelectionType::Simple,
        2 => SelectionType::Semantic,
        _ => SelectionType::Lines,
    }
}

impl TerminalView {
    // Shift always selects, so text can be copied out of programs that use
    // the mouse themselves.
    pub(super) fn reports_mouse(&self, mods: Modifiers) -> bool {
        let modes = self.screen.modes();
        modes.mouse != Mouse::Off && modes.sgr_mouse && !mods.shift
    }

    fn grid_point(&self, col: u16, row: u16) -> GridPoint {
        let line = i32::from(row) - self.screen.scrolled() as i32;
        GridPoint::new(Line(line), Column(usize::from(col)))
    }

    pub(super) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        // A click that only brings the pane into focus opens nothing.
        let was_focused = self.focus.is_focused(window);
        window.focus(&self.focus, cx);
        let Some(geometry) = self.geometry else {
            return;
        };
        let (col, row, side) = geometry.cell(event.position);
        self.click_link = None;
        // With the link key held a click opens what is under it, once the
        // disk says what that is (press_under). A plain click only opens
        // what hovering already found, on release (plain_press), so a click
        // to focus the pane or start a selection never waits on the disk,
        // and in a program that uses the mouse the press waits until it is
        // clearly a drag or a click. A held press
        // on text that only looks like a path (foo.rs:3 with no such file)
        // is kennel's all the same: it starts no selection and a program
        // using the mouse never gets it, since by the time the disk says
        // no the press is long over.
        let held = input::link_held(event.modifiers, platform::SYSTEM);
        if event.button == MouseButton::Left && held {
            match self.press_under(event.position, event.modifiers, Click::Open, cx) {
                Pressed::Now(target) => {
                    self.open_target(target, cx);
                    return;
                }
                Pressed::Waiting => return,
                Pressed::Nothing => {}
            }
        }
        let found = (event.button == MouseButton::Left && !held)
            .then(|| self.target_under(event.position, event.modifiers, cx))
            .flatten();
        let press = plain_press(
            input::plain_click(cx),
            was_focused,
            event.click_count,
            found.is_some(),
            self.reports_mouse(event.modifiers),
        );
        if press != PlainPress::Pass
            && let Some((target, _)) = found
        {
            self.click_link = Some(LinkPress {
                target,
                at: event.position,
                held_back: None,
            });
        }
        // On Windows a right click copies what is selected, even over a
        // path, as the system's terminals do; with nothing selected it
        // pastes, below, once no path's menu took it.
        let right = (event.button == MouseButton::Right && !self.reports_mouse(event.modifiers))
            .then(|| platform::right_click(platform::SYSTEM, self.selected()));
        if right == Some(platform::Console::Copy) {
            self.copy_and_clear(cx);
            return;
        }
        // A right click on a file path is its menu's, wherever the program
        // would have taken it: press_under finds none while the program
        // uses the mouse, unless ctrl (cmd) is held.
        if event.button == MouseButton::Right {
            match self.press_under(
                event.position,
                event.modifiers,
                Click::Menu(event.position),
                cx,
            ) {
                Pressed::Now(Target::File(place)) => {
                    self.card = None;
                    cx.emit(TerminalEvent::FileMenu(place, event.position));
                    return;
                }
                Pressed::Waiting => return,
                Pressed::Now(_) | Pressed::Nothing => {}
            }
        }
        if self.reports_mouse(event.modifiers) {
            if let Some(code) = button_code(event.button) {
                let mods = report_mods(event.modifiers);
                let report = keys::mouse_report(code, mods, col, row, false);
                if press == PlainPress::HoldBack
                    && let Some(link) = &mut self.click_link
                {
                    link.held_back = Some((code, report));
                    return;
                }
                self.write(report);
                self.pressed = Some(code);
                // A click into a program that takes the mouse may answer
                // what it asked, as a key would.
                self.answered(cx);
            }
            return;
        }
        match event.button {
            MouseButton::Left => {
                let ty = selection_type(event.click_count);
                self.screen
                    .start_selection(ty, self.grid_point(col, row), side);
                self.drag = Some(Drag {
                    at: event.position,
                    autoscroll: None,
                });
                cx.notify();
            }
            MouseButton::Middle => {
                if let Some(text) = clipboard::read_primary(cx) {
                    self.paste_text(&text, cx);
                }
            }
            MouseButton::Right if right == Some(platform::Console::Paste) => {
                self.paste_clipboard(cx);
            }
            _ => {}
        }
    }

    // Moves arrive from anywhere in the window, so a drag keeps following
    // the pointer after it leaves the pane.
    pub(super) fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        hovered: bool,
        cx: &mut Context<TerminalView>,
    ) {
        let Some(geometry) = self.geometry else {
            return;
        };
        if let Some(drag) = &mut self.drag {
            if event.pressed_button != Some(MouseButton::Left) {
                self.end_drag(cx);
                return;
            }
            drag.at = event.position;
            self.extend_selection(cx);
            self.autoscroll(geometry.outside(event.position), cx);
            return;
        }
        let left = event.pressed_button == Some(MouseButton::Left);
        match self
            .click_link
            .as_ref()
            .map(|l| l.moved(event.position, left))
        {
            Some(Next::Forget) => self.click_link = None,
            Some(Next::HandOver) => {
                let link = self.click_link.take();
                self.hand_over(link, cx);
            }
            Some(Next::Wait | Next::Open) | None => {}
        }
        let holding = self.click_link.as_ref().is_some_and(LinkPress::holds_back);
        // A tab, a folder or files from outside dragged across the pane
        // move with the button held, but that press was never the program's.
        let hovered = hovered && !cx.has_active_drag();
        self.pointer = hovered.then_some((event.position, event.modifiers));
        let found = if hovered {
            self.target_under(event.position, event.modifiers, cx)
        } else {
            self.lookups.left();
            None
        };
        self.hover(found, cx);
        if !hovered || holding || !self.reports_mouse(event.modifiers) {
            return;
        }
        let code = match (
            event.pressed_button.and_then(button_code),
            self.screen.modes().mouse,
        ) {
            (Some(button), Mouse::Drag | Mouse::Motion) => button + DRAG,
            (None, Mouse::Motion) => MOTION,
            _ => return,
        };
        let (col, row, _) = geometry.cell(event.position);
        if self.last_motion.replace((col, row)) != Some((col, row)) {
            let mods = report_mods(event.modifiers);
            self.write(keys::mouse_report(code, mods, col, row, false));
        }
    }

    pub(super) fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<TerminalView>) {
        // A click, not a drag: open the link instead of selecting.
        if let Some(link) = self.click_link.take() {
            if link.released(event.position) == Next::Open {
                self.drag = None;
                self.screen.clear_selection();
                self.open_target(link.target, cx);
                cx.notify();
                return;
            }
            self.hand_over(Some(link), cx);
        }
        if self.drag.is_some() {
            self.end_drag(cx);
            return;
        }
        let (Some(code), Some(geometry)) = (self.pressed.take(), self.geometry) else {
            return;
        };
        let (col, row, _) = geometry.cell(event.position);
        let mods = report_mods(event.modifiers);
        self.write(keys::mouse_report(code, mods, col, row, true));
    }

    // A press on a link that turned into a drag goes to the program that
    // uses the mouse after all, late, so its release does too.
    fn hand_over(&mut self, link: Option<LinkPress>, cx: &mut Context<TerminalView>) {
        if let Some((code, report)) = link.and_then(|l| l.held_back) {
            self.write(report);
            self.pressed = Some(code);
            self.answered(cx);
        }
    }

    pub(super) fn scroll_wheel(
        &mut self,
        event: &ScrollWheelEvent,
        cx: &mut Context<TerminalView>,
    ) {
        let Some(geometry) = self.geometry else {
            return;
        };
        let line_h = geometry.metrics.line_h;
        let mut dy = event.delta.pixel_delta(line_h).y;
        let modes = self.screen.modes();
        let own = modes.mouse == Mouse::Off && !(modes.alt_screen && modes.alt_scroll);
        // The scrollback itself, under a trackpad: what runs past its ends
        // goes into the band, which stretches and bounces as a list does.
        if own && event.delta.precise() && !self.calm {
            let h = f32::from(line_h);
            let above = (self.screen.history() - self.screen.scrolled()) as f32 * h;
            let below = self.screen.scrolled() as f32 * h;
            let mut band = self.band.borrow_mut();
            let shift = band.shift();
            let moved = band.scroll(
                f32::from(dy),
                above,
                below,
                self.screen.history() > 0,
                event.touch_phase.into(),
                Instant::now(),
            );
            if band.moving() || band.shift() != shift {
                cx.notify();
            }
            dy = gpui_kit::px(moved);
            self.glide = 0;
            self.gliding = None;
        }
        let lines = self.wheel.lines(dy, line_h, event.touch_phase);
        if lines == 0 {
            return;
        }
        let (up, n) = (lines > 0, lines.unsigned_abs() as usize);
        if modes.mouse != Mouse::Off {
            let (col, row, _) = geometry.cell(event.position);
            self.write(keys::scroll(up, col, row, modes.sgr_mouse).repeat(n));
        } else if modes.alt_screen && modes.alt_scroll {
            let arrow = KeyEvent::new(
                if up { KeyCode::Up } else { KeyCode::Down },
                KeyModifiers::NONE,
            );
            if let Some(bytes) = keys::encode(&arrow, modes.app_cursor) {
                self.write(bytes.repeat(n));
            }
        } else if !event.delta.precise() && !self.calm {
            self.glide_by(lines, cx);
        } else {
            self.scroll(lines, cx);
        }
    }

    // A wheel's notch scrolls the scrollback a line or a few at a time,
    // one step a frame, rather than all of its lines at once.
    fn glide_by(&mut self, lines: i32, cx: &mut Context<TerminalView>) {
        if self.glide.signum() == -lines.signum() {
            self.glide = 0;
        }
        // A glide under way picks up the new lines itself.
        let running = self.glide != 0;
        self.glide += lines;
        if running {
            return;
        }
        self.gliding = Some(cx.spawn(async move |this, cx| {
            loop {
                let more = this.update(cx, |this, cx| {
                    let step = glide_step(this.glide);
                    this.glide -= step;
                    if step != 0 {
                        this.scroll(step, cx);
                    }
                    this.glide != 0
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
                cx.background_executor().timer(GLIDE_EVERY).await;
            }
        }));
    }

    fn extend_selection(&mut self, cx: &mut Context<TerminalView>) {
        let (Some(drag), Some(geometry)) = (&self.drag, self.geometry) else {
            return;
        };
        let (col, row, side) = geometry.cell(drag.at);
        self.screen
            .update_selection(self.grid_point(col, row), side);
        cx.notify();
    }

    fn autoscroll(&mut self, direction: i32, cx: &mut Context<TerminalView>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        if direction == 0 {
            drag.autoscroll = None;
            return;
        }
        if drag
            .autoscroll
            .as_ref()
            .is_some_and(|(d, _)| *d == direction)
        {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AUTOSCROLL_EVERY).await;
                let step = this.update(cx, |this, cx| {
                    this.screen.scroll(direction);
                    this.caught_up();
                    this.extend_selection(cx);
                });
                if step.is_err() {
                    break;
                }
            }
        });
        drag.autoscroll = Some((direction, task));
    }

    // Like other X11 and Wayland terminals, a finished selection becomes the
    // primary selection, which middle click pastes.
    pub(super) fn end_drag(&mut self, cx: &mut Context<TerminalView>) {
        self.drag = None;
        if let Some(text) = self.copy_text() {
            clipboard::write_primary(cx, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_glides_a_line_at_a_time_and_a_spin_catches_up() {
        let steps = |mut left: i32| {
            let mut seen = Vec::new();
            while left != 0 {
                let step = glide_step(left);
                left -= step;
                seen.push(step);
            }
            seen
        };
        assert_eq!(steps(3), [1, 1, 1]);
        assert_eq!(steps(-3), [-1, -1, -1]);
        assert_eq!(steps(30).iter().sum::<i32>(), 30);
        assert!(steps(30).len() <= 12, "{:?}", steps(30));
        assert_eq!(glide_step(0), 0);
    }
    use gpui_kit::{NavigationDirection, px};

    #[test]
    fn wheel_keeps_the_remainder() {
        let mut wheel = Wheel::default();
        let line = px(18.);
        assert_eq!(wheel.lines(px(54.), line, TouchPhase::Moved), 3);
        assert_eq!(wheel.lines(px(10.), line, TouchPhase::Moved), 0);
        assert_eq!(wheel.lines(px(10.), line, TouchPhase::Moved), 1);
        assert_eq!(wheel.lines(px(-40.), line, TouchPhase::Moved), -2);
        // A new touchpad gesture forgets the last one's leftover.
        wheel.lines(px(9.), line, TouchPhase::Moved);
        assert_eq!(wheel.lines(px(9.), line, TouchPhase::Started), 0);
        assert_eq!(wheel.lines(px(9.), line, TouchPhase::Moved), 1);
    }

    #[test]
    fn clicks_pick_the_selection_kind() {
        assert_eq!(selection_type(1), SelectionType::Simple);
        assert_eq!(selection_type(2), SelectionType::Semantic);
        assert_eq!(selection_type(3), SelectionType::Lines);
        assert_eq!(selection_type(4), SelectionType::Lines);
    }

    #[test]
    fn a_plain_click_on_a_link_opens_it_where_kennel_selects() {
        assert_eq!(plain_press(true, true, 1, true, false), PlainPress::Watch);
        // A press and a release on the same spot is a click; a drag is not.
        let at = gpui_kit::point(px(100.), px(40.));
        assert!(stayed(at, at));
        assert!(stayed(at, gpui_kit::point(px(103.), px(37.))));
        assert!(!stayed(at, gpui_kit::point(px(104.), px(40.))));
        assert!(!stayed(at, gpui_kit::point(px(100.), px(60.))));
    }

    #[test]
    fn a_plain_click_on_a_link_opens_it_in_programs_that_use_the_mouse() {
        assert_eq!(plain_press(true, true, 1, true, true), PlainPress::HoldBack);
        // Off the link, the press is the program's as always.
        assert_eq!(plain_press(true, true, 1, false, true), PlainPress::Pass);
    }

    #[test]
    fn some_plain_clicks_never_open_a_link() {
        for reports in [false, true] {
            // Settings say only the link key opens links.
            assert_eq!(plain_press(false, true, 1, true, reports), PlainPress::Pass);
            // A click that brings the pane into focus.
            assert_eq!(plain_press(true, false, 1, true, reports), PlainPress::Pass);
            // The second and third clicks of a double or triple click.
            assert_eq!(plain_press(true, true, 2, true, reports), PlainPress::Pass);
            assert_eq!(plain_press(true, true, 3, true, reports), PlainPress::Pass);
            // Nothing to open under the pointer.
            assert_eq!(plain_press(true, true, 1, false, reports), PlainPress::Pass);
        }
    }

    fn press_at(x: f32, held_back: bool) -> LinkPress {
        LinkPress {
            target: Target::Url("https://kennel.dev".into()),
            at: gpui_kit::point(px(x), px(40.)),
            held_back: held_back.then(|| (0, b"\x1b[<0;3;2M".to_vec())),
        }
    }

    #[test]
    fn a_press_held_back_from_the_program_waits_out_small_moves() {
        let press = press_at(100., true);
        // Under the slop, though into another cell: still a click, and the
        // program hears nothing of the move.
        assert_eq!(
            press.moved(gpui_kit::point(px(103.), px(40.)), true),
            Next::Wait
        );
        assert!(press.holds_back());
        assert_eq!(
            press.released(gpui_kit::point(px(102.), px(41.))),
            Next::Open
        );
    }

    #[test]
    fn a_press_held_back_from_the_program_goes_to_it_once_it_drags() {
        let press = press_at(100., true);
        assert_eq!(
            press.moved(gpui_kit::point(px(108.), px(40.)), true),
            Next::HandOver
        );
        // Let go away from the link without a move seen in between.
        assert_eq!(
            press.released(gpui_kit::point(px(130.), px(40.))),
            Next::HandOver
        );
    }

    #[test]
    fn a_press_held_back_is_forgotten_when_the_button_came_up_unseen() {
        let press = press_at(100., true);
        assert_eq!(
            press.moved(gpui_kit::point(px(100.), px(40.)), false),
            Next::Forget
        );
        assert_eq!(
            press.moved(gpui_kit::point(px(160.), px(40.)), false),
            Next::Forget
        );
    }

    #[test]
    fn a_press_where_kennel_selects_holds_nothing_back() {
        let press = press_at(100., false);
        assert!(!press.holds_back());
        // Its drag is the selection's; only the release decides.
        assert_eq!(
            press.moved(gpui_kit::point(px(160.), px(40.)), true),
            Next::Wait
        );
        assert_eq!(
            press.moved(gpui_kit::point(px(160.), px(40.)), false),
            Next::Wait
        );
        assert_eq!(
            press.released(gpui_kit::point(px(160.), px(40.))),
            Next::HandOver
        );
    }

    #[test]
    fn buttons_and_modifiers() {
        assert_eq!(button_code(MouseButton::Right), Some(2));
        let back = MouseButton::Navigate(NavigationDirection::Back);
        assert_eq!(button_code(back), None);
        let m = Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(report_mods(m), KeyModifiers::CONTROL | KeyModifiers::SHIFT);
    }
}
