use super::*;
use crate::provider::Provider;
use crate::state;

fn tab(name: &str) -> TabSpec {
    TabSpec {
        chosen_account: None,
        resume: None,
        name: Some(name.into()),
        cwd: "/".into(),
        provider: Provider::Shell,
        session: Some(format!("session-{name}")),
        folder: None,
        above: None,
        agent: None,
        note: None,
        pinned: false,
        screen: None,
        brake: None,
        forked_from: None,
        not_run: None,
        workspace: None,
        pane: None,
        account: None,
    }
}

fn column(width: f32, split: Option<f32>) -> Column {
    Column { width, split }
}

const AREA: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 1200.0,
    h: 600.0,
};

#[test]
fn splitting_and_closing_keep_reading_order() {
    let mut l = Layout::one("a");
    assert_eq!(l.split(0, Side::Right, "b"), Some(1));
    assert_eq!(l.shown, ["a", "b"]);
    assert_eq!(l.columns, [column(0.5, None), column(0.5, None)]);
    // b's column becomes two stacked panes, c below b.
    assert_eq!(l.split(1, Side::Down, "c"), Some(2));
    assert_eq!(l.shown, ["a", "b", "c"]);
    // A third pane in one column is not offered.
    assert_eq!(l.split(2, Side::Up, "x"), None);
    // A column left of a: everything after it moves along.
    assert_eq!(l.split(0, Side::Left, "d"), Some(0));
    assert_eq!(l.shown, ["d", "a", "b", "c"]);
    // Four panes: no fifth.
    assert_eq!(l.split(0, Side::Down, "x"), None);
    assert_eq!(l.add_end(true, "x"), None);
    // Closing b gives its column to c, which took its room.
    assert_eq!(l.close(2), Some(2));
    assert_eq!(l.shown, ["d", "a", "c"]);
    assert_eq!(l.places(), 3);
    // Closing a column shares its width with the columns either side.
    assert_eq!(l.close(1), Some(0));
    assert_eq!(l.shown, ["d", "c"]);
    let widths: f32 = l.columns.iter().map(|c| c.width).sum();
    assert!((widths - 1.0).abs() < 1e-5, "{:?}", l.columns);
    assert_eq!(l.close(0), Some(0));
    assert_eq!(l, Layout::one("c"));
    // The last pane never goes.
    assert_eq!(l.close(0), None);
}

#[test]
fn side_by_side_fills_a_fresh_layout() {
    let two = Layout::side_by_side(vec![1, 2]).unwrap();
    assert_eq!(two.columns, [column(0.5, None), column(0.5, None)]);
    let four = Layout::side_by_side(vec![1, 2, 3, 4]).unwrap();
    assert_eq!(four.places(), 4);
    assert_eq!(four.columns.len(), 2);
    assert!(Layout::side_by_side(vec![1, 2, 3, 4, 5]).is_none());
}

#[test]
fn a_drop_shows_where_it_lands_and_never_breaks_a_limit() {
    let one = Layout::one(1);
    // The middle replaces, an edge splits, the far strip adds a column.
    assert_eq!(drop_at(&one, AREA, (600.0, 300.0), &9).unwrap().shown, [9]);
    let right = drop_at(&one, AREA, (1000.0, 300.0), &9).unwrap();
    assert_eq!(right.shown, [1, 9]);
    let below = drop_at(&one, AREA, (600.0, 550.0), &9).unwrap();
    assert_eq!(
        (below.shown.as_slice(), below.columns.len()),
        (&[1, 9][..], 1)
    );
    let left_end = drop_at(&one, AREA, (5.0, 300.0), &9).unwrap();
    assert_eq!(left_end.shown, [9, 1]);
    // Outside the pane area, or onto itself, nothing.
    assert_eq!(drop_at(&one, AREA, (-5.0, 300.0), &9), None);
    assert_eq!(drop_at(&one, AREA, (600.0, 300.0), &1), None);
    assert_eq!(drop_at(&one, AREA, (1000.0, 300.0), &1), None);

    // A pane dragged onto another's middle swaps them; onto an edge it
    // moves there and its old place closes up.
    let two = Layout::side_by_side(vec![1, 2]).unwrap();
    assert_eq!(
        drop_at(&two, AREA, (300.0, 300.0), &2).unwrap().shown,
        [2, 1]
    );
    let moved = drop_at(&two, AREA, (300.0, 550.0), &2).unwrap();
    assert_eq!(moved.shown, [1, 2]);
    assert_eq!(moved.columns, [column(1.0, Some(0.5))]);

    // Three columns: an edge that would make a fourth replaces instead.
    let three = Layout::side_by_side(vec![1, 2, 3]).unwrap();
    assert_eq!(
        drop_at(&three, AREA, (350.0, 300.0), &9).unwrap().shown,
        [9, 2, 3]
    );
    // Four panes: only replace and swap.
    let four = Layout::side_by_side(vec![1, 2, 3, 4]).unwrap();
    for x in [5.0, 100.0, 550.0, 1195.0] {
        for y in [10.0, 150.0, 290.0, 590.0] {
            if let Some(after) = drop_at(&four, AREA, (x, y), &9) {
                assert_eq!(after.columns, four.columns, "{x},{y}");
            }
        }
    }
}

#[test]
fn the_focus_keys_go_to_the_pane_that_way() {
    // Big left beside two stacked: 0 | 1 over 2.
    let big_left = [column(0.5, None), column(0.5, Some(0.5))];
    assert_eq!(neighbor(&big_left, 0, Side::Right), Some(1));
    assert_eq!(neighbor(&big_left, 1, Side::Left), Some(0));
    assert_eq!(neighbor(&big_left, 2, Side::Left), Some(0));
    assert_eq!(neighbor(&big_left, 1, Side::Down), Some(2));
    assert_eq!(neighbor(&big_left, 2, Side::Up), Some(1));
    // At the edge, nowhere.
    assert_eq!(neighbor(&big_left, 0, Side::Left), None);
    assert_eq!(neighbor(&big_left, 0, Side::Up), None);
    assert_eq!(neighbor(&big_left, 2, Side::Down), None);
    // A 2 by 2 grid whose columns split at different heights: right from
    // the bottom left goes to the pane sharing most of its edge.
    let grid = [column(0.5, Some(0.3)), column(0.5, Some(0.6))];
    assert_eq!(neighbor(&grid, 1, Side::Right), Some(3));
    assert_eq!(neighbor(&grid, 0, Side::Right), Some(2));
    // One pane has no neighbors, and a place past the end none either.
    assert_eq!(neighbor(&[], 0, Side::Right), None);
    assert_eq!(neighbor(&big_left, 7, Side::Right), None);
}

#[test]
fn dragging_a_line_keeps_every_pane_at_its_least_and_widths_whole() {
    let mut three = vec![
        column(1.0 / 3.0, None),
        column(1.0 / 3.0, Some(0.5)),
        column(1.0 / 3.0, None),
    ];
    assert_eq!(
        lines(&three),
        [Line::Between(0), Line::Between(1), Line::Across(1)]
    );
    drag_line(&mut three, Line::Between(0), 0.5, 0.1);
    assert!((three[0].width - 0.5).abs() < 1e-5);
    assert!((three[1].width - 1.0 / 6.0).abs() < 1e-5);
    // Past the next column's least, it stops there.
    drag_line(&mut three, Line::Between(0), 0.9, 0.1);
    assert!((three[1].width - 0.1).abs() < 1e-5, "{three:?}");
    let sum: f32 = three.iter().map(|c| c.width).sum();
    assert!((sum - 1.0).abs() < 1e-5);
    // Across a column, within the split's own range.
    drag_line(&mut three, Line::Across(1), 0.99, 0.05);
    assert_eq!(three[1].split, Some(0.9));
    drag_line(&mut three, Line::Across(1), f32::NAN, 0.05);
    assert_eq!(three[1].split, Some(0.9));
    // A double click evens the two sides.
    even_line(&mut three, Line::Between(0));
    assert!((three[0].width - three[1].width).abs() < 1e-5);
    even_line(&mut three, Line::Across(1));
    assert_eq!(three[1].split, Some(0.5));
    // A line that isn't there changes nothing.
    let before = three.clone();
    drag_line(&mut three, Line::Across(0), 0.2, 0.1);
    drag_line(&mut three, Line::Between(2), 0.2, 0.1);
    assert_eq!(three, before);
}

#[test]
fn a_small_pane_area_shows_the_focused_column_or_pane() {
    let grid = [column(0.5, Some(0.5)), column(0.5, Some(0.5))];
    let places = |shown: Vec<(usize, Rect)>| shown.into_iter().map(|(p, _)| p).collect::<Vec<_>>();
    // Room for all four.
    assert_eq!(
        places(fitted(&grid, &[3], AREA, 360.0, 200.0, false)),
        [0, 1, 2, 3]
    );
    // Too narrow for two columns: the focused one, at the full width.
    let narrow = Rect { w: 600.0, ..AREA };
    let shown = fitted(&grid, &[3], narrow, 360.0, 200.0, false);
    assert_eq!(places(shown.clone()), [2, 3]);
    assert_eq!(shown[0].1.w, 600.0);
    // Too short for two stacked: only the focused one of each column, or
    // the top one where focus is elsewhere.
    let short = Rect { h: 300.0, ..AREA };
    assert_eq!(
        places(fitted(&grid, &[3], short, 360.0, 200.0, false)),
        [0, 3]
    );
    // Zoomed, the focused pane alone fills the area.
    let zoomed = fitted(&grid, &[2], AREA, 360.0, 200.0, true);
    assert_eq!(zoomed, [(2, AREA)]);
    // One pane is always shown, however small.
    let tiny = Rect {
        x: 0.0,
        y: 0.0,
        w: 10.0,
        h: 10.0,
    };
    assert_eq!(places(fitted(&[], &[0], tiny, 360.0, 200.0, false)), [0]);
}

// Three columns as two drops on one pane leave them, a half and two
// quarters, in a pane area with room for two at 360 each.
#[test]
fn a_narrow_pane_area_shows_the_columns_it_has_room_for() {
    let three = [column(0.5, None), column(0.25, None), column(0.25, None)];
    let places = |shown: &[(usize, Rect)]| shown.iter().map(|(p, _)| *p).collect::<Vec<_>>();
    let area = Rect { w: 968.0, ..AREA };
    // The focused pane and the one kept after it, whatever their order.
    let shown = fitted(&three, &[2, 0], area, 360.0, 200.0, false);
    assert_eq!(places(&shown), [0, 2]);
    assert!(shown.iter().all(|(_, r)| r.w >= 360.0), "{shown:?}");
    let across: f32 = shown.iter().map(|(_, r)| r.w).sum();
    assert!((across - 968.0).abs() < 0.01);
    assert_eq!(shown[1].1.x, shown[0].1.w);
    // With nothing else kept, the nearest to the focused one.
    assert_eq!(
        places(&fitted(&three, &[2], area, 360.0, 200.0, false)),
        [1, 2]
    );
    assert_eq!(
        places(&fitted(&three, &[0], area, 360.0, 200.0, false)),
        [0, 1]
    );
    // Room for three at 360, though the quarters are narrower: all three,
    // none under 360, the rest to the half.
    let wider = Rect { w: 1100.0, ..AREA };
    let shown = fitted(&three, &[2, 0], wider, 360.0, 200.0, false);
    assert_eq!(places(&shown), [0, 1, 2]);
    let widths: Vec<f32> = shown.iter().map(|(_, r)| r.w).collect();
    assert_eq!(widths, [380.0, 360.0, 360.0]);
    // Wide enough for every saved width: the saved layout, exactly.
    let wide = Rect { w: 1600.0, ..AREA };
    let shown = fitted(&three, &[2, 0], wide, 360.0, 200.0, false);
    let saved: Vec<(usize, Rect)> = rects(&three, wide).into_iter().enumerate().collect();
    assert_eq!(shown, saved);
    // Room for one: the focused one, at the full width.
    let one = Rect { w: 500.0, ..AREA };
    let shown = fitted(&three, &[1, 0], one, 360.0, 200.0, false);
    assert_eq!(shown, [(1, one)]);
}

// Dropping on a pane of a split too wide for the window goes by the panes
// on screen, not where the hidden layout would put them.
#[test]
fn a_drop_aims_at_the_panes_on_screen() {
    let three = Layout {
        columns: vec![column(0.5, None), column(0.25, None), column(0.25, None)],
        shown: vec![1, 2, 3],
    };
    let area = Rect { w: 968.0, ..AREA };
    let drawn = fitted(&three.columns, &[2, 0], area, 360.0, 200.0, false);
    // Inside what is drawn of the third pane, where the saved layout has
    // the second. Its left edge would make a fourth column, so the drop
    // takes the pane.
    assert_eq!(drawn[1].0, 2);
    assert!(drawn[1].1.contains((650.0, 300.0)));
    let after = drop_in(&three, &drawn, area, (650.0, 300.0), &9).unwrap();
    assert_eq!(after.shown, [1, 2, 9]);
    assert_eq!(
        drop_at(&three, area, (650.0, 300.0), &9).unwrap().shown,
        [1, 9, 3]
    );
}

#[test]
fn a_hand_edited_layout_is_tidied() {
    let parse = |json: &str| state::parse(json).unwrap();
    let tabs = |n: usize, extra: &dyn Fn(usize) -> String| {
        (0..n)
            .map(|i| {
                format!(
                    r#"{{"cwd":"/","provider":"shell","session":null,"name":"t{i}"{}}}"#,
                    extra(i)
                )
            })
            .collect::<Vec<_>>()
            .join(",")
    };

    // A workspace that isn't there is the first; widths that don't add up
    // are made even; a split out of range is half; and the file still
    // loads whatever the numbers say.
    let text = format!(
        r#"{{"version":1,"active":0,"tabs":[{}],"workspaces":[
            {{"id":"w1","name":"Main","columns":[{{"width":3}},{{"width":-1,"split":7}}],"focus":9}}]}}"#,
        tabs(3, &|i| format!(r#","pane":{i},"workspace":"gone""#))
    );
    let s = parse(&text);
    assert!(s.tabs.iter().all(|t| t.workspace.is_none()));
    let main = &s.workspaces[0];
    assert_eq!(main.columns, [column(0.5, None), column(0.5, Some(0.5))]);
    // The active tab names no pane: it is in the focused one, which became
    // its pane, 0.
    assert_eq!(main.focus, 0);
    assert_eq!(s.active, 0);
    let panes: Vec<Option<u8>> = s.tabs.iter().map(|t| t.pane).collect();
    assert_eq!(panes, [None, Some(1), Some(2)]);

    // Four columns, five places: the first three columns and four places.
    let text = format!(
        r#"{{"version":1,"active":0,"tabs":[{}],"workspaces":[
            {{"id":"w1","name":"Main","columns":[{{"split":0.5}},{{"split":0.5}},{{}},{{}}]}}]}}"#,
        tabs(5, &|i| format!(r#","pane":{i}"#))
    );
    let s = parse(&text);
    assert_eq!(s.workspaces[0].places(), 4);
    assert!(s.workspaces[0].columns.len() <= MAX_COLUMNS);
    assert_eq!(s.tabs.iter().filter(|t| t.pane.is_some()).count(), 3);

    // Two tabs on one place: the first keeps it. A place nobody claims
    // closes up, and a pane past the end is cleared.
    let text = format!(
        r#"{{"version":1,"active":0,"tabs":[{}],"workspaces":[
            {{"id":"w1","name":"Main","columns":[{{"width":0.3}},{{"width":0.3}},{{"width":0.4}}],"focus":1}}]}}"#,
        tabs(3, &|i| [r#","pane":1"#, r#","pane":1"#, r#","pane":3"#][i]
            .to_string())
    );
    let s = parse(&text);
    // t0, the active tab, names pane 1, so focus is 1; t1 loses it, t2's
    // is past the end, so only one pane is left.
    assert_eq!(s.workspaces[0].columns, []);
    assert_eq!(s.workspaces[0].focus, 0);
    assert!(s.tabs.iter().all(|t| t.pane.is_none()));

    // Odd values in odd places never cost the file.
    let text = format!(
        r#"{{"version":1,"active":0,"workspace":7,"tabs":[{}],"workspaces":"lots"}}"#,
        tabs(2, &|_| r#","pane":"left","workspace":false"#.to_string())
    );
    let s = parse(&text);
    assert_eq!(s.tabs.len(), 2);
    assert!(s.workspaces.is_empty());

    // Two workspaces with one id: the first counts.
    let text = format!(
        r#"{{"version":1,"active":0,"tabs":[{}],"workspaces":[
            {{"id":"a","name":"Main"}},{{"id":"a","name":"Again"}},{{"name":"no id"}},{{"id":"b","name":""}}]}}"#,
        tabs(1, &|_| String::new())
    );
    let s = parse(&text);
    let names: Vec<&str> = s.workspaces.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["Main", "Workspace"]);
}

#[test]
fn a_current_workspace_without_the_active_tab_gets_one_of_its_own() {
    let text = r#"{"version":1,"active":0,"workspace":"b","tabs":[
        {"cwd":"/","provider":"shell","session":null,"name":"a1"},
        {"cwd":"/","provider":"shell","session":null,"name":"b1","workspace":"b","pane":1},
        {"cwd":"/","provider":"shell","session":null,"name":"b2","workspace":"b","pane":0}],
        "workspaces":[{"id":"a","name":"Main"},
            {"id":"b","name":"Side","columns":[{"width":0.5},{"width":0.5}],"focus":0}]}"#;
    let s = state::parse(text).unwrap();
    let name = |i: usize| s.tabs[i].name.clone().unwrap();
    assert_eq!(name(s.active), "b2");
    assert_eq!(s.tabs[s.active].pane, None);
    // a1 is shown in Main's one pane, and says so, as Main is not current.
    assert_eq!(s.tabs[0].pane, Some(0));
}

#[test]
fn a_folders_tabs_are_in_the_folders_workspace() {
    let text = r#"{"version":1,"active":0,"tabs":[
        {"cwd":"/","provider":"shell","session":null,"name":"in","folder":"f","workspace":"a"},
        {"cwd":"/","provider":"shell","session":null,"name":"deep","folder":"g"},
        {"cwd":"/","provider":"shell","session":null,"name":"loose","above":"f"}],
        "folders":[{"id":"f","name":"Client","workspace":"b"},
            {"id":"g","name":"Inner","parent":"f","workspace":"a"}],
        "workspaces":[{"id":"a","name":"Main"},{"id":"b","name":"Client work"}]}"#;
    let s = state::parse(text).unwrap();
    let by = |name: &str| {
        s.tabs
            .iter()
            .find(|t| t.name.as_deref() == Some(name))
            .unwrap()
    };
    assert_eq!(by("in").workspace.as_deref(), Some("b"));
    assert_eq!(by("deep").workspace.as_deref(), Some("b"));
    // A folder inside another is in its top folder's workspace and names none.
    assert_eq!(s.folders[1].workspace, None);
    // A loose tab in Main may not sit above Client work's folder.
    assert_eq!(by("loose").workspace, None);
    assert_eq!(by("loose").above, None);
}

#[test]
fn each_workspaces_tabs_stay_together_in_sidebar_order() {
    let text = r#"{"version":1,"active":3,"tabs":[
        {"cwd":"/","provider":"shell","session":null,"name":"b1","workspace":"b"},
        {"cwd":"/","provider":"shell","session":null,"name":"a1"},
        {"cwd":"/","provider":"shell","session":null,"name":"b2","workspace":"b","pinned":true},
        {"cwd":"/","provider":"shell","session":null,"name":"a2","folder":"f"},
        {"cwd":"/","provider":"shell","session":null,"name":"a3"}],
        "folders":[{"id":"f","name":"Work"}],
        "workspaces":[{"id":"a","name":"Main"},{"id":"b","name":"Side"}]}"#;
    let s = state::parse(text).unwrap();
    let names: Vec<&str> = s.tabs.iter().map(|t| t.name.as_deref().unwrap()).collect();
    assert_eq!(names, ["a2", "a1", "a3", "b2", "b1"]);
    // The active tab followed its tab, not its place.
    assert_eq!(names[s.active], "a2");
}

#[test]
fn reordering_workspaces_keeps_every_tab_and_folder_in_its_own() {
    let text = r#"{"version":1,"active":0,"workspace":"b","tabs":[
        {"cwd":"/","provider":"shell","session":null,"name":"a1"},
        {"cwd":"/","provider":"shell","session":null,"name":"b1","workspace":"b","folder":"f"},
        {"cwd":"/","provider":"shell","session":null,"name":"c1","workspace":"c"}],
        "folders":[{"id":"f","name":"Client","workspace":"b"}],
        "workspaces":[{"id":"a","name":"Main"},{"id":"b","name":"Client work"},
            {"id":"c","name":"Side"}]}"#;
    let mut s = state::parse(text).unwrap();
    let mut current = index_of(&s.workspaces, s.workspace.as_deref());
    let mut world = World {
        spaces: &mut s.workspaces,
        current: &mut current,
        active: &mut s.active,
        tabs: &mut s.tabs,
        folders: &mut s.folders,
    };
    // Client work goes first: Main's tabs now name Main, and Client
    // work's name nothing.
    assert!(world.reorder(1, 0));
    assert!(!world.reorder(0, 0));
    let names: Vec<&str> = s.workspaces.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["Client work", "Main", "Side"]);
    assert_eq!(current, 0, "the one on screen stays on screen");
    let by = |name: &str| {
        s.tabs
            .iter()
            .find(|t| t.name.as_deref() == Some(name))
            .unwrap()
    };
    assert_eq!(by("a1").workspace.as_deref(), Some("a"));
    assert_eq!(by("b1").workspace, None);
    assert_eq!(by("c1").workspace.as_deref(), Some("c"));
    assert_eq!(s.folders[0].workspace, None);
    let order: Vec<&str> = s.tabs.iter().map(|t| t.name.as_deref().unwrap()).collect();
    assert_eq!(order, ["b1", "a1", "c1"]);
    assert_eq!(s.tabs[s.active].name.as_deref(), Some("b1"));
}

// ---- The property test ---------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

struct Model {
    spaces: Vec<Space>,
    current: usize,
    active: usize,
    tabs: Vec<TabSpec>,
    folders: Vec<Folder>,
    // Every tab that should be there, by name.
    alive: Vec<String>,
    made: usize,
}

impl Model {
    fn world(&mut self) -> World<'_, TabSpec> {
        World {
            spaces: &mut self.spaces,
            current: &mut self.current,
            active: &mut self.active,
            tabs: &mut self.tabs,
            folders: &mut self.folders,
        }
    }

    fn of_current(&self) -> Vec<usize> {
        tabs_of(&self.spaces, &self.tabs, self.current)
    }

    fn state(&self) -> State {
        State {
            active: self.active,
            tabs: self.tabs.clone(),
            folders: self.folders.clone(),
            workspaces: self.spaces.clone(),
            workspace: id_for(&self.spaces, self.current),
            snoozes: Vec::new(),
        }
    }

    fn arrange(&mut self) {
        let order = arrange(&self.spaces, &self.folders, &mut self.tabs);
        self.active = moved(&order, self.active);
    }

    fn check(&self, step: &str) {
        let spaces = &self.spaces;
        assert!(!spaces.is_empty() && self.current < spaces.len(), "{step}");
        let mut names: Vec<String> = self.tabs.iter().filter_map(|t| t.name.clone()).collect();
        let mut alive = self.alive.clone();
        names.sort();
        alive.sort();
        assert_eq!(names, alive, "a tab was lost or made up after {step}");
        let order: Vec<usize> = self.tabs.iter().map(|t| space_of(spaces, t)).collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]), "{step}: {order:?}");
        for (s, space) in spaces.iter().enumerate() {
            assert!(space.places() <= MAX_PANES, "{step}");
            assert!(space.columns.len() <= MAX_COLUMNS, "{step}");
            assert!(space.columns.len() != 1 || space.columns[0].split.is_some());
            if !space.columns.is_empty() {
                let sum: f32 = space.columns.iter().map(|c| c.width).sum();
                assert!((sum - 1.0).abs() < 0.001, "{step}: {:?}", space.columns);
                assert!(space.columns.iter().all(|c| c.width > 0.0));
            }
            let mine = tabs_of(spaces, &self.tabs, s);
            if mine.is_empty() {
                assert!(space.columns.is_empty() && space.focus == 0, "{step}");
                continue;
            }
            assert!(usize::from(space.focus) < space.places(), "{step}");
            let shown = layout(spaces, self.current, self.active, &self.tabs, s)
                .unwrap_or_else(|| panic!("{step}: a pane of {s} has no tab"));
            let on: Vec<usize> = mine
                .iter()
                .copied()
                .filter(|&i| pane_of(spaces, self.current, self.active, &self.tabs, i).is_some())
                .collect();
            assert_eq!(
                on.len(),
                space.places(),
                "{step}: a tab in two panes, or a pane in two tabs"
            );
            let mut sorted = shown.shown.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), shown.shown.len(), "{step}");
            if s == self.current {
                assert!(mine.contains(&self.active), "{step}");
                assert_eq!(self.tabs[self.active].pane, None, "{step}");
            }
        }
        for t in &self.tabs {
            if let Some(f) = t
                .folder
                .as_deref()
                .and_then(|id| self.folders.iter().position(|x| x.id == id))
            {
                assert_eq!(
                    space_of(spaces, t),
                    folder_space(spaces, &self.folders, f),
                    "{step}"
                );
            }
        }
        // What is saved loads back as it is.
        let text = state::encode(&self.state()).unwrap();
        let loaded = state::parse(std::str::from_utf8(&text).unwrap()).unwrap();
        let mut expected = self.state();
        if only_main(&expected.workspaces) {
            expected.workspaces.clear();
        }
        assert_eq!(loaded, expected, "{step}: the file says something else");
    }
}

#[test]
fn random_splits_moves_and_deletes_never_lose_a_tab_or_break_a_layout() {
    // How much of it really happened, so the test can't pass by doing
    // nothing: drops and splits that changed a layout, four-pane layouts,
    // and steps with three or more workspaces.
    let (mut drops, mut splits, mut four, mut many) = (0, 0, 0, 0);
    for seed in 1..=40u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut m = Model {
            spaces: vec![Space::main()],
            current: 0,
            active: 0,
            tabs: Vec::new(),
            folders: Vec::new(),
            alive: Vec::new(),
            made: 0,
        };
        for _ in 0..400 {
            let step = match rng.below(15) {
                0 | 1 => {
                    m.made += 1;
                    let mut spec = tab(&format!("t{}", m.made));
                    spec.workspace = id_for(&m.spaces, m.current);
                    let here: Vec<usize> = (0..m.folders.len())
                        .filter(|&f| folder_space(&m.spaces, &m.folders, f) == m.current)
                        .collect();
                    if !here.is_empty() && rng.below(3) == 0 {
                        spec.folder = Some(m.folders[here[rng.below(here.len())]].id.clone());
                    }
                    m.alive.push(spec.name.clone().unwrap());
                    m.tabs.push(spec);
                    let new = m.tabs.len() - 1;
                    let order = arrange(&m.spaces, &m.folders, &mut m.tabs);
                    m.active = moved(&order, m.active);
                    let new = moved(&order, new);
                    m.world().add(new);
                    "add"
                }
                2 => {
                    let i = rng.below(m.tabs.len());
                    m.world().show(i);
                    "show"
                }
                3 => {
                    let off: Vec<usize> = m
                        .of_current()
                        .into_iter()
                        .filter(|&i| !on_screen(&m.spaces, m.current, m.active, &m.tabs, i))
                        .collect();
                    if let Some(&i) = off.get(rng.below(off.len())) {
                        let side = [Side::Left, Side::Right, Side::Up, Side::Down][rng.below(4)];
                        splits += usize::from(m.world().split(side, i));
                    }
                    "split"
                }
                4 => {
                    m.world().close_pane();
                    "close pane"
                }
                5 => {
                    let (a, b) = (rng.below(4), rng.below(4));
                    m.world().swap(a, b);
                    "swap"
                }
                6 => {
                    let here = m.of_current();
                    if let Some(&i) = here.get(rng.below(here.len())) {
                        let point = (rng.below(1210) as f32 - 5.0, rng.below(610) as f32 - 5.0);
                        drops += usize::from(m.world().drop(AREA, point, i));
                    }
                    "drop"
                }
                7 if !m.tabs.is_empty() => {
                    let i = rng.below(m.tabs.len());
                    let to = rng.below(m.spaces.len());
                    m.world().move_to(i, to);
                    "move to workspace"
                }
                8 if !m.tabs.is_empty() => {
                    let i = rng.below(m.tabs.len());
                    let gone = m.world().remove(i);
                    m.alive.retain(|n| Some(n) != gone.name.as_ref());
                    "close tab"
                }
                9 => {
                    let s = rng.below(m.spaces.len());
                    m.world().delete(s);
                    "delete workspace"
                }
                10 if m.spaces.len() < 5 => {
                    m.world().new_space("w");
                    "new workspace"
                }
                11 => {
                    let mut here = m.of_current();
                    let n = 2 + rng.below(3);
                    let mut picked = Vec::new();
                    while picked.len() < n && !here.is_empty() {
                        picked.push(here.remove(rng.below(here.len())));
                    }
                    m.world().side_by_side(&picked);
                    "side by side"
                }
                12 if m.folders.len() < 6 => {
                    let mut folder = Folder::new("f");
                    folder.workspace = id_for(&m.spaces, m.current);
                    if !m.folders.is_empty() && rng.below(2) == 0 {
                        let parent = rng.below(m.folders.len());
                        folder.parent = Some(m.folders[parent].id.clone());
                        folder.workspace = None;
                    }
                    m.folders.push(folder);
                    m.arrange();
                    "new folder"
                }
                13 if !m.folders.is_empty() => {
                    let f = rng.below(m.folders.len());
                    let to = rng.below(m.spaces.len());
                    m.world().move_folder(f, to);
                    "move folder"
                }
                14 => {
                    let (from, to) = (rng.below(m.spaces.len()), rng.below(m.spaces.len()));
                    m.world().reorder(from, to);
                    "reorder workspaces"
                }
                _ => "nothing",
            };
            m.check(&format!("{step} (seed {seed})"));
            four += usize::from(m.spaces.iter().any(|s| s.places() == MAX_PANES));
            many += usize::from(m.spaces.len() >= 3);
        }
    }
    assert!(
        drops > 500 && splits > 200,
        "{drops} drops, {splits} splits"
    );
    assert!(
        four > 500 && many > 500,
        "{four} with four panes, {many} with three workspaces"
    );
}
