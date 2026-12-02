//! Keyboard focus through dialogs and settings, pressed for real in a
//! window that never reaches a screen (headless.rs). What each test checks
//! is in docs/design/keyboard-focus.md, "Tests".

use std::time::Duration;

use gpui_kit::{Point, point};

use super::style::px;

use super::confirm::{ConfirmDialog, HOLD};
use super::fx::SlideKey;
use super::headless::Headless;
use super::keyboard::TabClaim;
use super::workspace::Overlay;
use crate::app::Confirm;
use crate::platform;
use crate::prefs::ThemeChoice;

fn claim(h: &mut Headless, forward: bool) -> TabClaim {
    h.read(|this, window, cx| this.tab_claim(forward, window, cx))
}

fn open_confirm(h: &mut Headless, held: bool) {
    h.window.update(|this, window, cx| {
        let dialog = ConfirmDialog::new(Confirm::Quit, &this.kennel);
        let dialog = if held { dialog.asked() } else { dialog };
        this.open_overlay(Overlay::Confirm(dialog), window, cx);
    });
    h.window.draw();
}

fn yes_focused(h: &mut Headless) -> Option<bool> {
    h.read(|this, _, _| match &this.overlay {
        Some(Overlay::Confirm(dialog)) => Some(dialog.focus_is_yes()),
        _ => None,
    })
}

fn is_open(h: &mut Headless) -> bool {
    h.read(|this, _, _| this.overlay.is_some())
}

// Somewhere over the window's middle, away from every button.
fn nowhere() -> Point<gpui_kit::Pixels> {
    point(px(4.), px(4.))
}

#[test]
fn settings_tab_goes_round_every_control_and_back_again() {
    let mut h = Headless::new();
    h.steps("settings");
    assert_eq!(h.focused(), "field:filter");
    let forward = h.round("tab", 400);
    // Round and back to the filter, through controls only, the theme cards
    // and the list of keys as one stop each, and never behind the sheet.
    assert!(forward.len() > 20, "{forward:?}");
    assert_eq!(forward.iter().filter(|f| *f == "themes").count(), 1);
    assert_eq!(forward.iter().filter(|f| *f == "keys").count(), 1);
    assert!(!forward.iter().any(|f| f == "nothing"));
    assert_eq!(h.focused(), "field:filter");
    assert!(h.inside());
    // Shift+tab from the filter goes to the page's last control, and tab
    // from there back to the filter.
    h.press("shift-tab");
    assert_eq!(Some(&h.focused()), forward.last());
    h.press("tab");
    assert_eq!(h.focused(), "field:filter");
}

#[test]
fn shift_tab_goes_the_same_way_back() {
    for steps in ["new-tab", "picker", "library", "workspaces", "agent-form"] {
        let mut h = Headless::new();
        h.steps(steps);
        // Back from the home round to it, then forward again from the first
        // control on the way: the same stops the other way round.
        let back = h.round("shift-tab", 60);
        assert!(!back.is_empty(), "{steps}");
        for _ in 0..back.len() {
            h.press("shift-tab");
        }
        let mut forward = vec![h.focused()];
        for _ in 1..back.len() {
            h.press("tab");
            forward.push(h.focused());
        }
        forward.reverse();
        assert_eq!(forward, back, "{steps}");
    }
}

#[test]
fn settings_scrolls_to_the_control_tab_lands_on() {
    let mut h = Headless::new();
    h.steps("settings");
    let top = h.read(|this, _, _| match &this.overlay {
        Some(Overlay::Settings(page)) => page.scroll.offset().y,
        _ => px(1.),
    });
    assert_eq!(top, px(0.));
    // Back from the filter is the last control on the page, at its foot.
    h.press("shift-tab");
    h.window.draw();
    let offset = h.read(|this, _, _| match &this.overlay {
        Some(Overlay::Settings(page)) => page.scroll.offset().y,
        _ => px(0.),
    });
    assert!(offset < px(0.), "{offset:?}");
}

#[test]
fn the_folder_field_completes_and_the_task_field_moves_on() {
    let mut h = Headless::new();
    h.steps("new-tab");
    assert_eq!(h.focused(), "field:folder");
    // The folder field's tab is its own: it completes and keeps the keys.
    assert_eq!(claim(&mut h, true), TabClaim::Completes);
    h.press("tab");
    assert_eq!(h.focused(), "field:folder");
    // Shift+tab from it goes back, to the dialog's last control.
    assert_eq!(claim(&mut h, false), TabClaim::None);
    h.press("shift-tab");
    assert_eq!(h.focused(), "control:Open");
    // The task field is reached, and tab there goes on in reading order
    // to the buttons under it, not back up to the folder field.
    h.press("shift-tab");
    h.press("shift-tab");
    assert_eq!(h.focused(), "field:task");
    assert_eq!(claim(&mut h, true), TabClaim::None);
    h.press("tab");
    assert_eq!(h.focused(), "control:Cancel");
    h.press("tab");
    assert_eq!(h.focused(), "control:Open");
    // And on round to the field again.
    h.press("tab");
    assert_eq!(h.focused(), "field:folder");
    assert!(h.inside());
}

#[test]
fn the_pickers_search_field_switches_search_inside_and_shift_tab_leaves() {
    for (steps, sessions, there, last) in [
        ("picker", 0, true, "control:Library"),
        // The library's search inside is by its field; with sessions the
        // selected one's buttons end the page, after the toolbar's agent
        // choice and the ··· of copies at the title.
        ("library", 2, true, "control:Continue In…"),
        // A session whose folder is gone can't go on, so it has none of
        // those buttons and the ··· of copies ends the page.
        ("library", 2, false, "control:Copy"),
        // With no sessions it has no toolbar, and its one button ends it.
        ("library", 0, true, "control:New Tab…"),
    ] {
        let mut h = Headless::new();
        h.steps(steps);
        if sessions > 0 {
            let folder = std::env::temp_dir();
            let folder = if there {
                folder
            } else {
                folder.join("kennel-test-folder-that-is-gone")
            };
            give_sessions_in(&mut h, sessions, &folder);
        }
        let inside = |h: &mut Headless| {
            h.read(|this, _, _| match &this.overlay {
                Some(Overlay::Picker(picker)) => picker.inside,
                Some(Overlay::Library(library)) => library.inside,
                _ => panic!("closed"),
            })
        };
        assert_eq!(h.focused(), "field:search");
        assert_eq!(claim(&mut h, true), TabClaim::Completes);
        assert!(!inside(&mut h));
        h.press("tab");
        assert!(inside(&mut h), "{steps}");
        assert_eq!(h.focused(), "field:search");
        h.press("tab");
        assert!(!inside(&mut h));
        // Back from the field goes round to the last control, and on from
        // there comes back to the field.
        let back = h.round("shift-tab", 40);
        assert_eq!(
            back.first().map(String::as_str),
            Some(last),
            "{steps}: {back:?}"
        );
        assert!(!back.iter().any(|f| f == "nothing"));
        assert_eq!(h.focused(), "field:search");
        h.press("shift-tab");
        h.press("tab");
        assert_eq!(h.focused(), "field:search");
    }
}

// `n` sessions in the list the picker and the library read, each with a
// transcript of its own that isn't there, in place of what the scan of the
// empty home found. They ran in the temporary folder, a folder every
// system has: "/tmp" isn't one on Windows, where the library would take
// the sessions' folder for gone.
fn give_sessions(h: &mut Headless, n: usize) {
    give_sessions_in(h, n, &std::env::temp_dir());
}

// The same, run in `cwd`.
fn give_sessions_in(h: &mut Headless, n: usize, cwd: &std::path::Path) {
    h.window.update(|this, _, cx| {
        let now = std::time::SystemTime::now();
        let list = (0..n)
            .map(|i| kennel::sessions::Session {
                provider: kennel::provider::Provider::Claude,
                id: format!("00000000-0000-4000-8000-{i:012}"),
                cwd: cwd.to_path_buf(),
                title: format!("session {i}"),
                modified: now,
                config: "/tmp/.claude".into(),
                path: format!("/tmp/.claude/projects/-tmp/{i}.jsonl").into(),
                headless: false,
                version: None,
            })
            .collect();
        this.sessions = Some(list);
        this.refilter_library(cx);
    });
    h.window.draw();
}

#[test]
fn esc_clears_the_search_before_it_closes_the_picker() {
    let mut h = Headless::new();
    h.steps("picker");
    h.window.simulate_input("api");
    h.window.draw();
    h.press("escape");
    let query = h.read(|this, _, cx| match &this.overlay {
        Some(Overlay::Picker(picker)) => picker.query(cx),
        _ => "closed".into(),
    });
    assert_eq!(query, "");
    h.press("escape");
    assert!(!is_open(&mut h));
}

#[test]
fn your_own_question_moves_its_focus_with_tab_and_the_arrows() {
    let mut h = Headless::new();
    open_confirm(&mut h, false);
    // Quit starts on the answer you asked for.
    assert_eq!(yes_focused(&mut h), Some(true));
    assert_eq!(claim(&mut h, true), TabClaim::None);
    let first_is_yes = platform::window::PRIMARY_FIRST;
    h.press("shift-tab");
    assert_eq!(yes_focused(&mut h), Some(first_is_yes));
    h.press("tab");
    assert_eq!(yes_focused(&mut h), Some(!first_is_yes));
    h.press("left");
    assert_eq!(yes_focused(&mut h), Some(first_is_yes));
    h.press("right");
    assert_eq!(yes_focused(&mut h), Some(!first_is_yes));
    // The keys stay on the question itself, never behind it.
    assert_eq!(h.focused(), "surface");
    // Esc closes it without an answer.
    h.press("escape");
    assert!(!is_open(&mut h));
}

#[test]
fn a_held_question_moves_nothing_and_enter_after_tab_says_no() {
    let mut h = Headless::new();
    let before = h.focused();
    open_confirm(&mut h, true);
    // From outside: on the answer that changes nothing, and held.
    assert_eq!(yes_focused(&mut h), Some(false));
    for key in ["tab", "shift-tab", "left", "right"] {
        h.press(key);
        assert_eq!(yes_focused(&mut h), Some(false), "{key}");
    }
    assert_eq!(claim(&mut h, true), TabClaim::Held);
    assert_eq!(claim(&mut h, false), TabClaim::Held);
    // A tab then enter typed into a shell as it came up: no.
    h.press("tab");
    h.press("enter");
    assert!(!is_open(&mut h));
    assert_eq!(h.focused(), before);
    // Left alone for the hold, the next key moves it, and each key starts
    // the hold again.
    open_confirm(&mut h, true);
    std::thread::sleep(HOLD + Duration::from_millis(150));
    h.press("tab");
    assert_eq!(yes_focused(&mut h), Some(!platform::window::PRIMARY_FIRST));
    h.press("shift-tab");
    assert_eq!(yes_focused(&mut h), Some(!platform::window::PRIMARY_FIRST));
    h.press("escape");
    assert!(!is_open(&mut h));
}

// From "Add agent…", enter opens its list and the last line, your own
// command, opens the form.
fn own_agent(h: &mut Headless) {
    h.press("enter");
    let lines = h.read(|this, _, _| this.agent_choices().len());
    for _ in 1..lines {
        h.press("down");
    }
    h.press("enter");
}

#[test]
fn the_agent_form_gives_the_keys_back_to_the_button_that_opened_it() {
    let mut h = Headless::new();
    h.steps("settings");
    h.tab_to("control:Add Agent…");
    own_agent(&mut h);
    let form = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Agent(_))));
    assert!(form);
    h.press("escape");
    let settings = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Settings(_))));
    assert!(settings);
    // Once drawn, the keys go on to the control (return_to_opener).
    h.window.draw();
    assert_eq!(h.focused(), "control:Add Agent…");
    // Esc again closes settings, and the keys go back where they were.
    h.press("escape");
    assert!(!is_open(&mut h));
}

// A preset picked from the list is added at once, and leaves the list.
#[test]
fn a_preset_picked_from_add_agent_is_added() {
    let mut h = Headless::new();
    h.steps("settings");
    h.tab_to("control:Add Agent…");
    let first = h.read(|this, _, _| this.agent_choices()[0].clone().expect("a preset"));
    h.press("enter");
    h.press("enter");
    assert!(h.read(|this, _, _| this.kennel.agent(&first.name).is_some()));
    let left = h.read(|this, _, _| this.agent_choices());
    assert!(!left.iter().flatten().any(|a| a.name == first.name));
    assert_eq!(left.last(), Some(&None));
}

#[test]
fn saving_the_agent_form_gives_the_keys_back_to_the_button_that_opened_it() {
    let mut h = Headless::new();
    h.steps("settings");
    h.tab_to("control:Add Agent…");
    let before = h.read(|this, _, _| this.kennel.agents.len());
    own_agent(&mut h);
    h.steps("agent-field=0:bot,agent-field=1:bot_--fast");
    h.press("enter");
    let settings = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Settings(_))));
    assert!(settings);
    // The new agent's row brings a remove button ahead of the button, so
    // counting stops from the filter would land one short.
    h.window.draw();
    assert_eq!(h.focused(), "control:Add Agent…");
    // And it opens the form again, adding nothing.
    own_agent(&mut h);
    let form = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Agent(_))));
    assert!(form);
    assert_eq!(h.read(|this, _, _| this.kennel.agents.len()), before + 1);
}

#[test]
fn renaming_a_set_from_settings_gives_the_keys_back_to_its_rename_button() {
    let mut h = Headless::new();
    h.window.update(|this, _, _| {
        let set = |name: &str| kennel::sets::Set {
            name: name.into(),
            ..Default::default()
        };
        let file = kennel::sets::SetFile {
            sets: vec![set("api"), set("web")],
            ..Default::default()
        };
        kennel::sets::save(this.kennel.state_dir(), &file).unwrap();
        assert!(this.kennel.reload_sets().is_none());
    });
    h.steps("settings-at=tabs");
    h.tab_to("control:Rename api");
    h.press("enter");
    let form = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::SetName(_))));
    assert!(form);
    h.window.update(|this, window, cx| {
        if let Some(Overlay::SetName(form)) = &this.overlay {
            form.set("docs", window, cx);
        }
    });
    h.press("enter");
    let settings = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Settings(_))));
    assert!(settings);
    // The button it was opened from is named after the set, and that
    // changed: the keys find it by its new name.
    h.window.draw();
    assert_eq!(h.focused(), "control:Rename docs");
}

#[test]
fn closing_a_dialog_gives_the_keys_back() {
    for steps in [
        "settings",
        "new-tab",
        "picker",
        "library",
        "help",
        "workspaces",
    ] {
        let mut h = Headless::new();
        let before = h.focused();
        h.steps(steps);
        assert_ne!(h.focused(), before, "{steps}");
        h.press("tab");
        h.press("escape");
        // A field cleared by the first esc closes on the second.
        if is_open(&mut h) {
            h.press("escape");
        }
        assert!(!is_open(&mut h), "{steps}");
        assert_eq!(h.focused(), before, "{steps}");
    }
}

#[test]
fn the_ring_comes_with_the_keyboard_and_goes_with_the_mouse() {
    let mut h = Headless::new();
    h.bring_front();
    h.steps("settings");
    h.press("tab");
    assert!(h.focused().starts_with("control:"));
    assert!(h.ring_would_show());
    h.window.simulate_mouse_move(nowhere());
    h.window.draw();
    assert!(!h.ring_would_show());
    // The keys stay where they were.
    assert!(h.focused().starts_with("control:"));
}

// Behind another app the keys stay where they were but nothing shows where:
// no ring on a control, no lit edge on a field, as the system's own windows
// do. Back in front, the ring comes back with them.
#[test]
fn the_ring_shows_only_while_the_window_has_the_keys() {
    let mut h = Headless::new();
    h.bring_front();
    h.steps("settings");
    h.press("tab");
    let on = h.focused();
    assert!(on.starts_with("control:"), "{on}");
    assert!(h.ring_would_show());
    h.send_back();
    assert!(!h.active());
    assert!(!h.ring_would_show());
    assert!(!super::controls::in_key_window());
    assert_eq!(h.focused(), on);
    h.bring_front();
    assert!(h.active());
    assert!(h.ring_would_show());
    assert_eq!(h.focused(), on);
}

#[test]
fn the_demo_steps_draw_a_ring_in_a_dialog_and_in_settings() {
    // What a screenshot of the ring is taken with (ui/demo.rs, press=).
    for (steps, on) in [
        ("settings,press=tab", "control:Done"),
        ("new-tab,press=shift-tab", "control:Open"),
    ] {
        let mut h = Headless::new();
        h.bring_front();
        h.steps(steps);
        h.window.draw();
        assert_eq!(h.focused(), on, "{steps}");
        assert!(h.ring_would_show(), "{steps}");
    }
}

fn font_list(h: &mut Headless) -> Option<usize> {
    h.read(|this, _, _| match &this.overlay {
        Some(Overlay::Settings(page)) => page.popup,
        _ => None,
    })
}

// The terminal font's pop-up button opens its list with space, on the font
// in use; esc closes the list and leaves the sheet open, enter uses the lit
// line and closes it, and tab closes it on its way to the next control.
#[test]
fn the_font_list_opens_on_its_button_and_esc_enter_and_tab_close_it() {
    let mut h = Headless::new();
    h.steps("settings");
    h.tab_to("control:Font");
    assert_eq!(font_list(&mut h), None);
    h.press("space");
    assert_eq!(font_list(&mut h), Some(0));
    // Default is the first line, so up stays there.
    h.press("up");
    assert_eq!(font_list(&mut h), Some(0));
    h.press("escape");
    assert_eq!(font_list(&mut h), None);
    assert!(is_open(&mut h));
    assert_eq!(h.focused(), "control:Font");
    h.press("space");
    h.press("enter");
    assert_eq!(font_list(&mut h), None);
    assert!(is_open(&mut h));
    h.press("space");
    assert!(font_list(&mut h).is_some());
    h.press("tab");
    assert_eq!(font_list(&mut h), None);
    assert_ne!(h.focused(), "control:Font");
}

// Pressed with the pointer, the font's button gives the keys to the pane:
// down and up step through its list instead of reaching the theme cards or
// the filter's caret, stopping at its ends, and esc closes only the list.
#[test]
fn the_font_list_pressed_by_the_pointer_keeps_the_arrows() {
    crate::terminal::offer_for_test(&["Test Mono", "Test Code"]);
    let mut h = Headless::new();
    h.steps("settings");
    assert_eq!(h.focused(), "field:filter");
    h.window
        .update(|this, window, cx| this.press_popup(0, window, cx));
    h.window.draw();
    assert_eq!(font_list(&mut h), Some(0));
    assert_ne!(h.focused(), "field:filter");
    h.press("down");
    assert_eq!(font_list(&mut h), Some(1));
    h.press("down");
    h.press("down");
    assert_eq!(font_list(&mut h), Some(2));
    h.press("up");
    assert_eq!(font_list(&mut h), Some(1));
    let cards = h.read(|this, _, _| match &this.overlay {
        Some(Overlay::Settings(page)) => page.cursor,
        _ => Some("closed"),
    });
    assert_eq!(cards, None);
    h.press("escape");
    assert_eq!(font_list(&mut h), None);
    assert!(is_open(&mut h));
}

// Space on a list the pointer opened uses the lit line, as enter does.
#[test]
fn space_uses_the_lit_font_on_a_list_the_pointer_opened() {
    crate::terminal::offer_for_test(&["Test Mono", "Test Code"]);
    let mut h = Headless::new();
    h.steps("settings");
    h.window
        .update(|this, window, cx| this.press_popup(0, window, cx));
    h.window.draw();
    h.press("down");
    h.press("space");
    assert_eq!(font_list(&mut h), None);
    assert!(is_open(&mut h));
    let family = h.read(|this, _, _| this.prefs.font_family.clone());
    assert_eq!(family, "Test Mono");
}

// A filter that leaves the font's row out takes its open list with it, so
// nothing is left to catch a press on the sheet.
#[test]
fn the_font_list_goes_when_the_filter_hides_its_button() {
    let mut h = Headless::new();
    h.steps("settings,font-list");
    assert_eq!(font_list(&mut h), Some(0));
    h.steps("settings-filter=sleep");
    h.window.draw();
    assert_eq!(font_list(&mut h), None);
}

// The new tab dialog with its lists open and its worktree on, "Who wrote
// this?" with no project, and the usage popover all draw, and the keys
// stay inside each: what they show changed look, not where the keys go.
#[test]
fn the_new_tab_dialog_who_wrote_this_and_the_usage_popover_draw_in_their_states() {
    for steps in [
        "new-tab,folder=~/",
        "new-tab,more,more-filter=zzz",
        "new-tab,worktree,branch=try",
        "who",
        "who,who-query=zzz",
        "usage",
    ] {
        let mut h = Headless::new();
        h.steps(steps);
        assert!(is_open(&mut h), "{steps}");
        assert!(h.inside(), "{steps}");
    }
}

// The library's ··· menu of copies: None when shut or the library closed,
// else the line lit in it.
fn copies(h: &mut Headless) -> Option<Option<usize>> {
    h.read(|this, _, _| match &this.overlay {
        Some(Overlay::Library(library)) => library.copies,
        _ => None,
    })
}

fn clipboard(h: &mut Headless) -> Option<String> {
    h.read(|_, _, cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

fn selected_id(h: &mut Headless) -> String {
    h.read(|this, _, _| this.highlighted_session().unwrap().id)
}

// With the keys on the ··· button, enter and space press it: they open the
// menu on its first line, and once a line is lit they copy it.
#[test]
fn enter_on_the_copies_button_copies_the_lit_line() {
    for open in ["space", "enter"] {
        let mut h = Headless::new();
        h.steps("library");
        give_sessions(&mut h, 2);
        // Back from the field, past the selected session's buttons.
        while h.focused() != "control:Copy" {
            h.press("shift-tab");
        }
        h.press(open);
        assert_eq!(copies(&mut h), Some(Some(0)), "{open}");
        h.press("down");
        assert_eq!(copies(&mut h), Some(Some(1)), "{open}");
        h.press("enter");
        assert_eq!(copies(&mut h), None, "{open}");
        assert!(is_open(&mut h));
        let id = selected_id(&mut h);
        assert_eq!(clipboard(&mut h), Some(id), "{open}");
    }
}

// From the search field, enter copies the lit line, esc shuts the menu and
// leaves the library open, and a click elsewhere on the page or typing
// shuts it.
#[test]
fn the_copies_menu_copies_with_enter_and_shuts_with_esc_a_click_or_typing() {
    let mut h = Headless::new();
    h.steps("library");
    give_sessions(&mut h, 2);
    assert_eq!(h.focused(), "field:search");
    h.steps("library-copies=1");
    assert_eq!(copies(&mut h), Some(Some(1)));
    h.press("enter");
    assert_eq!(copies(&mut h), None);
    let id = selected_id(&mut h);
    assert_eq!(clipboard(&mut h), Some(id));

    h.steps("library-copies=0");
    h.press("escape");
    assert_eq!(copies(&mut h), None);
    assert!(is_open(&mut h));

    h.steps("library-copies=0");
    let middle = h.read(|_, window, _| {
        let size = window.viewport_size();
        point(size.width / 2., size.height / 2.)
    });
    h.window.simulate_click(middle, gpui_kit::MouseButton::Left);
    h.window.draw();
    assert_eq!(copies(&mut h), None);
    assert!(is_open(&mut h));

    h.steps("library-copies");
    assert_eq!(copies(&mut h), Some(None));
    h.window.simulate_input("s");
    h.window.draw();
    assert_eq!(copies(&mut h), None);
    assert!(is_open(&mut h));
}

// A segmented control is one stop, on its chosen segment, as a radio group
// is: the arrows move the keys between its segments, space picks the one
// they are on, and tab goes on from any of them to the next control.
#[test]
fn a_segmented_control_is_one_stop_with_the_arrows_inside_it() {
    let theme = |h: &mut Headless| h.read(|this, _, _| this.prefs.theme);
    let mut h = Headless::new();
    h.steps("settings");
    // Laid out once, its segments have their focus handles.
    h.window.draw();
    let modes = ["control:System", "control:Light", "control:Dark"];
    let forward = h.round("tab", 400);
    let stops: Vec<&String> = forward
        .iter()
        .filter(|f| modes.contains(&f.as_str()))
        .collect();
    assert_eq!(stops, ["control:System"]);
    h.tab_to("control:System");
    h.press("right");
    assert_eq!(h.focused(), "control:Light");
    assert_eq!(theme(&mut h), crate::prefs::ThemeChoice::System);
    h.press("right");
    h.press("right");
    assert_eq!(h.focused(), "control:Dark");
    h.press("space");
    assert_eq!(theme(&mut h), crate::prefs::ThemeChoice::Dark);
    h.press("home");
    assert_eq!(h.focused(), "control:System");
    h.press("tab");
    assert!(!modes.contains(&h.focused().as_str()), "{}", h.focused());
    h.press("shift-tab");
    assert_eq!(h.focused(), "control:Dark");
}

// Where the ring is drawn on the theme mode control this frame: the
// segment the keys are on, while the keyboard put them there.
fn mode_ring(h: &mut Headless) -> Option<usize> {
    h.window.update(|this, window, cx| {
        let chosen = [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark]
            .iter()
            .position(|&c| c == this.prefs.theme);
        this.slide(SlideKey::Mode, chosen, window, cx).ring
    })
}

// With the chosen segment in the middle, tab leaves from whichever
// segment the keys are on rather than stopping at the chosen one on its
// way out, and shift-tab comes back to the chosen one. The ring goes
// with the arrows.
#[test]
fn tab_leaves_a_segmented_control_from_any_segment() {
    let mut h = Headless::new();
    h.bring_front();
    h.steps("settings");
    h.window.draw();
    h.tab_to("control:System");
    assert_eq!(mode_ring(&mut h), Some(0));
    h.press("right");
    assert_eq!(h.focused(), "control:Light");
    assert_eq!(mode_ring(&mut h), Some(1));
    h.press("space");
    assert_eq!(h.read(|this, _, _| this.prefs.theme), ThemeChoice::Light);
    h.window.draw();
    h.press("home");
    assert_eq!(h.focused(), "control:System");
    assert_eq!(mode_ring(&mut h), Some(0));
    h.press("tab");
    let after = h.focused();
    assert!(!after.starts_with("control:System"), "{after}");
    assert!(
        !["control:Light", "control:Dark"].contains(&after.as_str()),
        "{after}"
    );
    h.press("shift-tab");
    assert_eq!(h.focused(), "control:Light");
    assert_eq!(mode_ring(&mut h), Some(1));
}

// A control that loses a segment, as the workspace strip does when a
// workspace is deleted, keeps its arrows on the segments still drawn.
#[test]
fn the_arrows_stay_on_a_segmented_control_that_lost_a_segment() {
    let mut h = Headless::new();
    h.steps("new-workspace=a,new-workspace=b");
    h.window.draw();
    let count = |h: &mut Headless| h.read(|this, _, _| this.kennel.spaces.len());
    assert_eq!(count(&mut h), 3);
    h.window.update(|this, _, cx| {
        assert!(this.kennel.delete_workspace(2));
        cx.notify();
    });
    h.window.draw();
    assert_eq!(count(&mut h), 2);
    let names: Vec<String> = h.read(|this, _, _| {
        this.kennel
            .spaces
            .iter()
            .map(|s| format!("control:{}", s.name))
            .collect()
    });
    h.window.update(|this, window, cx| {
        let stops = this.fx.stops(SlideKey::Workspaces, cx);
        window.focus(&stops[0], cx);
    });
    h.window.draw();
    assert_eq!(h.focused(), names[0]);
    h.press("end");
    assert_eq!(h.focused(), names[1]);
    h.press("right");
    assert_eq!(h.focused(), names[1]);
    h.press("left");
    assert_eq!(h.focused(), names[0]);
}
