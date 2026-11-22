//! Composing text in kennel's fields, the way an input method sends it:
//! the marked text stays in the field underlined until it is committed,
//! is replaced as a whole while it changes, and the candidates are placed
//! at the field's caret. Pressed in a window that never reaches a screen
//! (headless.rs). The terminal's side is in terminal/ime.rs.

use std::ops::Range;

use gpui_kit::component::input::InputState;
use gpui_kit::{Bounds, Entity, EntityInputHandler, Pixels, point, size};

use super::headless::Headless;
use super::style::px;
use super::workspace::{Overlay, Workspace};

// The field each surface types into.
fn field(this: &Workspace) -> Entity<InputState> {
    match &this.overlay {
        Some(Overlay::Picker(picker)) => picker.query.clone(),
        Some(Overlay::Switcher(switcher)) => switcher.query.clone(),
        _ => panic!("no field open"),
    }
}

// One step an input method takes.
enum Step<'a> {
    Mark(&'a str, Option<Range<usize>>),
    Commit(&'a str),
}

struct Seen {
    value: String,
    marked: Option<Range<usize>>,
}

fn send(h: &mut Headless, step: &Step) -> Seen {
    let seen = h.window.update(|this, window, cx| {
        let field = field(this);
        field.update(cx, |state, cx| {
            match step {
                Step::Mark(text, selected) => {
                    state.replace_and_mark_text_in_range(None, text, selected.clone(), window, cx)
                }
                Step::Commit(text) => state.replace_text_in_range(None, text, window, cx),
            }
            Seen {
                value: state.value().to_string(),
                marked: state.marked_text_range(window, cx),
            }
        })
    });
    h.window.draw();
    seen
}

// Where the candidates would go for the field's caret.
fn candidates_at(h: &mut Headless) -> Option<Bounds<Pixels>> {
    h.window.update(|this, window, cx| {
        let field = field(this);
        field.update(cx, |state, cx| {
            let caret = state.selected_text_range(false, window, cx)?.range;
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(1000.)));
            state.bounds_for_range(caret, bounds, window, cx)
        })
    })
}

// Runs `steps` in a fresh field and returns what it holds after each.
fn compose(surface: &str, steps: &[Step]) -> (Vec<Seen>, Headless) {
    let mut h = Headless::new();
    h.steps(surface);
    let seen = steps.iter().map(|step| send(&mut h, step)).collect();
    (seen, h)
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

#[test]
fn pinyin_in_the_quick_switcher_is_replaced_until_it_is_picked() {
    let steps = [
        Step::Mark("n", None),
        Step::Mark("ni", None),
        Step::Mark("ni h", None),
        Step::Mark("ni hao", None),
        Step::Commit("你好"),
    ];
    let (seen, mut h) = compose("switcher", &steps);
    for (step, seen) in steps[..4].iter().zip(&seen) {
        let Step::Mark(text, _) = step else {
            unreachable!()
        };
        // The letters so far, once, and marked as composing.
        assert_eq!(seen.value, *text);
        assert_eq!(seen.marked, Some(0..utf16(text)));
    }
    assert_eq!(seen[4].value, "你好");
    assert_eq!(seen[4].marked, None);
    assert!(candidates_at(&mut h).is_some());
}

#[test]
fn kotoeri_in_the_session_picker_converts_and_commits() {
    let steps = [
        Step::Mark("k", None),
        Step::Mark("か", None),
        Step::Mark("かな", None),
        Step::Mark("仮名", Some(0..2)),
        Step::Commit("仮名"),
    ];
    let (seen, _) = compose("picker", &steps);
    assert_eq!(seen[2].value, "かな");
    assert_eq!(seen[3].value, "仮名");
    assert_eq!(seen[3].marked, Some(0..2));
    assert_eq!(seen[4].value, "仮名");
    assert_eq!(seen[4].marked, None);
}

#[test]
fn korean_jamo_commit_a_syllable_and_start_the_next() {
    let steps = [
        Step::Mark("ㅎ", None),
        Step::Mark("하", None),
        Step::Mark("한", None),
        Step::Commit("한"),
        Step::Mark("ㄱ", None),
        Step::Mark("글", None),
        Step::Commit("글"),
    ];
    let (seen, _) = compose("switcher", &steps);
    assert_eq!(seen[2].value, "한");
    assert_eq!(seen[2].marked, Some(0..1));
    // The committed syllable stays, and only the new one is marked.
    assert_eq!(seen[4].value, "한ㄱ");
    assert_eq!(seen[4].marked, Some(1..2));
    assert_eq!(seen[5].value, "한글");
    assert_eq!(seen[6].value, "한글");
    assert_eq!(seen[6].marked, None);
}

#[test]
fn a_dead_key_accent_becomes_its_letter() {
    let steps = [
        Step::Commit("caf"),
        Step::Mark("´", Some(1..1)),
        Step::Commit("é"),
    ];
    let (seen, _) = compose("picker", &steps);
    assert_eq!(seen[1].value, "caf´");
    assert_eq!(seen[1].marked, Some(3..4));
    assert_eq!(seen[2].value, "café");
    assert_eq!(seen[2].marked, None);
}

#[test]
fn cancelling_a_composition_leaves_the_field_as_it_was() {
    let steps = [
        Step::Commit("api"),
        Step::Mark("n", None),
        Step::Mark("ni", None),
        Step::Mark("", None),
    ];
    let (seen, _) = compose("switcher", &steps);
    assert_eq!(seen[2].value, "apini");
    assert_eq!(seen[3].value, "api");
    assert_eq!(seen[3].marked, None);
}
