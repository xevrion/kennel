//! The terminal as a screen reader reads it: one text run per row on screen,
//! with the caret where the cursor is. Built only while a screen reader is
//! connected, at most every READ_EVERY, and only after the view was told
//! something changed, so a terminal at rest costs nothing.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use gpui_kit::accesskit::{Node, NodeId, Rect, Role, TextPosition, TextSelection};
use gpui_kit::{A11ySubtreeBuilder, Pixels, Point};
use kennel::term::Screen;

// A spinner redraws many times a second; a screen reader told each one
// would never get a word out.
pub const READ_EVERY: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenText {
    pub rows: Vec<Row>,
    // The row the cursor is on and the char it sits before. None while the
    // program hides the cursor or it is scrolled out of view.
    pub caret: Option<(usize, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub text: String,
    // Each char of the text: its length in bytes, its column and its width
    // in cells. A char is a cell's whole text, accents and all.
    pub chars: Vec<Char>,
    // The row runs on into the next one: a long line the terminal wrapped.
    pub wraps: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Char {
    pub len: usize,
    pub col: u16,
    pub width: u8,
}

impl Row {
    // Whether each char is blank, as trimming and word starts see it.
    fn blanks(&self) -> Vec<bool> {
        let mut at = 0;
        self.chars
            .iter()
            .map(|c| {
                let blank = self.text[at..at + c.len].trim().is_empty();
                at += c.len;
                blank
            })
            .collect()
    }
}

impl ScreenText {
    // What the screen reader reads as the terminal's value.
    #[cfg(test)]
    pub fn value(&self) -> String {
        (0..self.rows.len()).map(|i| self.run_text(i)).collect()
    }

    // A row's text as its run holds it: a line break ends every row but the
    // last unless the line goes on in the next row.
    fn run_text(&self, i: usize) -> String {
        let mut text = self.rows[i].text.clone();
        if self.ends_line(i) {
            text.push('\n');
        }
        text
    }

    fn ends_line(&self, i: usize) -> bool {
        i + 1 < self.rows.len() && !self.rows[i].wraps
    }
}

// The rows in view, top first, without the blank rows under the last one
// that holds anything or the cursor. Each row's trailing blanks go, except
// up to the cursor, which may sit after a prompt's space.
pub fn read(screen: &Screen) -> ScreenText {
    let grid = screen.grid();
    let (cols, rows) = screen.size();
    let offset = grid.display_offset() as i32;
    let cursor = screen.cursor();
    let mut out = Vec::with_capacity(usize::from(rows));
    let mut caret = None;
    for y in 0..rows {
        let line = &grid[Line(i32::from(y) - offset)];
        let mut text = String::with_capacity(usize::from(cols));
        let mut chars = Vec::with_capacity(usize::from(cols));
        let mut at = None;
        for x in 0..cols {
            if cursor == Some((x, y)) {
                at = Some(chars.len());
            }
            let cell = &line[Column(usize::from(x))];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let start = text.len();
            text.push(cell.c);
            if let Some(extra) = cell.zerowidth() {
                text.extend(extra);
            }
            let width = if cell.flags.contains(Flags::WIDE_CHAR) {
                2
            } else {
                1
            };
            chars.push(Char {
                len: text.len() - start,
                col: x,
                width,
            });
        }
        let wraps = line[Column(usize::from(cols) - 1)]
            .flags
            .contains(Flags::WRAPLINE);
        let mut row = Row { text, chars, wraps };
        if !wraps {
            let filled = row
                .blanks()
                .iter()
                .rposition(|blank| !blank)
                .map_or(0, |i| i + 1);
            let keep = filled.max(at.unwrap_or(0)).min(row.chars.len());
            let bytes = row.chars[..keep].iter().map(|c| c.len).sum();
            row.chars.truncate(keep);
            row.text.truncate(bytes);
        }
        if let Some(at) = at {
            caret = Some((usize::from(y), at.min(row.chars.len())));
        }
        out.push(row);
    }
    let last_used = out
        .iter()
        .rposition(|row| !row.chars.is_empty())
        .max(caret.map(|(row, _)| row));
    out.truncate(last_used.map_or(0, |i| i + 1));
    ScreenText { rows: out, caret }
}

// Where the grid is drawn, in the window's device pixels, so each row's
// run has a box a screen reader can highlight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cells {
    pub origin: Point<Pixels>,
    pub cell_w: Pixels,
    pub line_h: Pixels,
    pub scale: f32,
}

// The terminal's nodes for one frame: a run per row, under the terminal's
// own node, and the caret, which goes on the terminal's node.
pub struct Subtree {
    pub runs: Vec<(NodeId, Node)>,
    pub caret: Option<TextSelection>,
}

pub fn subtree(text: &ScreenText, runs: Vec<Node>, id: impl Fn(usize) -> NodeId) -> Subtree {
    let ids: Vec<NodeId> = (0..runs.len()).map(id).collect();
    Subtree {
        caret: caret(text, &ids),
        runs: ids.into_iter().zip(runs).collect(),
    }
}

pub fn push(text: &ScreenText, runs: Vec<Node>, builder: &mut A11ySubtreeBuilder) {
    let tree = subtree(text, runs, |i| builder.synthetic_node_id(i));
    for (id, node) in tree.runs {
        builder.push_child(id, node);
    }
    if let Some(selection) = tree.caret {
        builder.parent_node().set_text_selection(selection);
    }
}

pub fn runs(text: &ScreenText, cells: Option<Cells>) -> Vec<Node> {
    (0..text.rows.len()).map(|i| run(text, i, cells)).collect()
}

fn run(text: &ScreenText, i: usize, cells: Option<Cells>) -> Node {
    let row = &text.rows[i];
    let mut node = Node::new(Role::TextRun);
    let mut lengths: Vec<u8> = row.chars.iter().map(|c| c.len.min(255) as u8).collect();
    if text.ends_line(i) {
        lengths.push(1);
    }
    node.set_value(text.run_text(i));
    node.set_character_lengths(lengths);
    node.set_word_starts(word_starts(row));
    if let Some(cells) = cells {
        let (w, h, s) = (
            f32::from(cells.cell_w),
            f32::from(cells.line_h),
            cells.scale,
        );
        let top = f32::from(cells.origin.y) + h * i as f32;
        let left = f32::from(cells.origin.x);
        let end: f32 = row
            .chars
            .last()
            .map_or(0., |c| (f32::from(c.col) + f32::from(c.width)) * w);
        node.set_bounds(Rect {
            x0: f64::from(left * s),
            y0: f64::from(top * s),
            x1: f64::from((left + end.max(w)) * s),
            y1: f64::from((top + h) * s),
        });
        let mut positions: Vec<f32> = row.chars.iter().map(|c| f32::from(c.col) * w * s).collect();
        let mut widths: Vec<f32> = row
            .chars
            .iter()
            .map(|c| f32::from(c.width) * w * s)
            .collect();
        if text.ends_line(i) {
            positions.push(end * s);
            widths.push(0.);
        }
        node.set_character_positions(positions);
        node.set_character_widths(widths);
    }
    node
}

// Where words start, as accesskit counts them: a word takes the blanks
// after it, and a row's leading blanks are a word of their own. The list
// holds u8s, so a word past the 255th char of a row goes unmarked.
fn word_starts(row: &Row) -> Vec<u8> {
    let blank = row.blanks();
    (1..blank.len().min(256))
        .filter(|&i| blank[i - 1] && !blank[i])
        .map(|i| i as u8)
        .collect()
}

fn caret(text: &ScreenText, ids: &[NodeId]) -> Option<TextSelection> {
    let (row, at) = text.caret?;
    let at = TextPosition {
        node: *ids.get(row)?,
        character_index: at,
    };
    Some(TextSelection {
        anchor: at,
        focus: at,
    })
}

// The runs last built, and the text and place they were built for. gpui
// asks for the nodes on every frame, also the many frames a sidebar's
// spinner draws while the screen stays the same; a copy of the built
// nodes costs a tenth of building them again.
#[derive(Default)]
pub struct Built {
    from: Option<(Rc<ScreenText>, Option<Cells>)>,
    runs: Vec<Node>,
}

impl Built {
    pub fn runs(&mut self, text: &Rc<ScreenText>, cells: Option<Cells>) -> Vec<Node> {
        let same = self
            .from
            .as_ref()
            .is_some_and(|(t, c)| Rc::ptr_eq(t, text) && *c == cells);
        if !same {
            self.runs = runs(text, cells);
            self.from = Some((text.clone(), cells));
        }
        self.runs.clone()
    }
}

// What the terminal's node needs from its view on a frame, shared with the
// closure gpui calls once the grid has laid out: where the grid is now
// (set while it lays out) and the runs last built.
#[derive(Clone, Default)]
pub struct Shared {
    pub place: Rc<Cell<Option<Cells>>>,
    pub built: Rc<RefCell<Built>>,
}

impl Shared {
    // gpui calls this after the terminal's grid has laid out this frame, so
    // `place` says where it is drawn now, not where it was a frame ago.
    pub fn push(&self, text: &Rc<ScreenText>, builder: &mut A11ySubtreeBuilder) {
        let runs = self.built.borrow_mut().runs(text, self.place.get());
        push(text, runs, builder);
    }

    fn forget(&self) {
        *self.built.borrow_mut() = Built::default();
    }
}

// When the text is read again: only once the view has been told something
// changed, and not sooner than READ_EVERY after the last read.
#[derive(Default)]
pub struct Reading {
    text: Option<Rc<ScreenText>>,
    changed: bool,
    read_at: Option<Instant>,
    // A redraw already asked for, for when the wait is over.
    waiting: bool,
    pub shared: Shared,
}

#[derive(Debug, PartialEq)]
pub enum Next {
    Read,
    Keep,
    // Changed, but read too lately: keep the last text and come back then.
    Wait(Duration),
}

impl Reading {
    pub fn changed(&mut self) {
        self.changed = true;
    }

    // No screen reader: nothing is kept.
    pub fn forget(&mut self) {
        self.text = None;
        self.read_at = None;
        self.shared.forget();
    }

    pub fn next(&self, now: Instant) -> Next {
        if self.text.is_none() {
            return Next::Read;
        }
        if !self.changed {
            return Next::Keep;
        }
        match self.read_at {
            Some(at) if now.duration_since(at) < READ_EVERY => {
                Next::Wait(READ_EVERY - now.duration_since(at))
            }
            _ => Next::Read,
        }
    }

    // The text for this frame, and how long to wait before drawing again
    // when a change came too soon after the last read: only once per wait,
    // so a stream of output asks for one redraw, not one per frame. Nothing
    // at all, and nothing kept, while no screen reader is connected.
    pub fn frame(
        &mut self,
        active: bool,
        now: Instant,
        read: impl FnOnce() -> ScreenText,
    ) -> (Option<Rc<ScreenText>>, Option<Duration>) {
        if !active {
            self.forget();
            return (None, None);
        }
        match self.next(now) {
            Next::Read => (Some(self.store(read(), now)), None),
            Next::Keep => (self.text(), None),
            Next::Wait(wait) => {
                let redraw = (!self.waiting).then_some(wait);
                self.waiting = true;
                (self.text(), redraw)
            }
        }
    }

    // The redraw asked for by `frame` has come.
    pub fn waited(&mut self) {
        self.waiting = false;
    }

    // The text just read. The same text as before keeps the old one, so
    // nothing new reaches the screen reader.
    pub fn store(&mut self, text: ScreenText, now: Instant) -> Rc<ScreenText> {
        self.changed = false;
        self.read_at = Some(now);
        match &self.text {
            Some(old) if **old == text => old.clone(),
            _ => self.text.insert(Rc::new(text)).clone(),
        }
    }

    pub fn text(&self) -> Option<Rc<ScreenText>> {
        self.text.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{Built, Cells, Next, READ_EVERY, Reading, ScreenText, read, runs, subtree};
    use accesskit_consumer::{Tree, TreeChangeHandler, TreeState};
    use gpui_kit::accesskit::{
        Node, NodeId, Role, TextPosition, TextSelection, Tree as TreeInfo, TreeId, TreeUpdate,
    };
    use gpui_kit::{Pixels, point};
    use kennel::term::{Colors, Rgb, Screen};
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    fn screen(cols: u16, rows: u16, bytes: &[u8]) -> Screen {
        let mut screen = Screen::new(cols, rows);
        let black = Rgb { r: 0, g: 0, b: 0 };
        let colors = Colors {
            fg: black,
            bg: black,
        };
        screen.feed(bytes, &colors);
        screen
    }

    struct Quiet;
    impl TreeChangeHandler for Quiet {
        fn node_added(&mut self, _: &accesskit_consumer::Node) {}
        fn node_updated(&mut self, _: &accesskit_consumer::Node, _: &accesskit_consumer::Node) {}
        fn focus_moved(
            &mut self,
            _: Option<&accesskit_consumer::Node>,
            _: Option<&accesskit_consumer::Node>,
        ) {
        }
        fn node_removed(&mut self, _: &accesskit_consumer::Node) {}
    }

    const TERMINAL: NodeId = NodeId(1);

    // The tree a screen reader's adapter builds: a window holding the
    // terminal, with what push hands gpui: the runs as the terminal's
    // children, by the ids it gave them, and the caret on the terminal.
    fn update(text: &ScreenText) -> TreeUpdate {
        let tree = subtree(text, runs(text, None), |i| NodeId(10 + i as u64));
        let mut window = Node::new(Role::Window);
        window.set_children(vec![TERMINAL]);
        let mut terminal = Node::new(Role::Terminal);
        terminal.set_label("proj, Claude");
        terminal.set_children(tree.runs.iter().map(|(id, _)| *id).collect::<Vec<_>>());
        if let Some(selection) = tree.caret {
            terminal.set_text_selection(selection);
        }
        let mut nodes = vec![(NodeId(0), window), (TERMINAL, terminal)];
        nodes.extend(tree.runs);
        TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(NodeId(0))),
            tree_id: TreeId::ROOT,
            focus: TERMINAL,
        }
    }

    fn tree(text: &ScreenText) -> Tree {
        Tree::new(update(text), true)
    }

    // What a screen reader reads off the terminal: its value, and the line
    // the caret is on with the caret's place in it.
    fn heard(tree: &Tree) -> (Option<String>, Option<(String, usize)>) {
        let state = tree.state();
        let node = terminal(state);
        let caret = node.text_selection_focus().map(|pos| {
            let line = node.line_range_from_index(pos.to_line_index()).unwrap();
            let text = line.text().trim_end_matches('\n').to_string();
            let start = line.start().to_global_utf16_index();
            (text, pos.to_global_utf16_index() - start)
        });
        (node.value(), caret)
    }

    fn terminal(state: &TreeState) -> accesskit_consumer::Node<'_> {
        state.node_by_tree_local_id(TERMINAL, TreeId::ROOT).unwrap()
    }

    #[test]
    fn the_terminal_reads_as_its_screen_with_the_caret_where_the_cursor_is() {
        let screen = screen(20, 6, b"$ ls\r\nsrc  docs\r\n$ ");
        let text = read(&screen);
        assert_eq!(text.value(), "$ ls\nsrc  docs\n$ ");
        let tree = tree(&text);
        let (value, caret) = heard(&tree);
        assert_eq!(value.as_deref(), Some("$ ls\nsrc  docs\n$ "));
        // After the prompt's space, which a trimmed row would have lost.
        assert_eq!(caret, Some(("$ ".to_string(), 2)));
    }

    #[test]
    fn a_wrapped_line_has_no_break_and_blank_rows_below_go() {
        let screen = screen(10, 6, b"0123456789abcde\r\n\r\ndone");
        let text = read(&screen);
        assert_eq!(text.rows.len(), 4);
        assert!(text.rows[0].wraps);
        assert_eq!(text.value(), "0123456789abcde\n\ndone");
        // Read line by line it goes row by row, as the screen shows it,
        // with no break between the wrapped rows.
        let tree = tree(&text);
        let node = terminal(tree.state());
        let line = |i| node.line_range_from_index(i).unwrap().text();
        assert_eq!(line(0), "0123456789");
        assert_eq!(line(1), "abcde\n");
        assert_eq!(line(3), "done");
    }

    #[test]
    fn wide_chars_and_accents_count_as_one_char_each() {
        let screen = screen(12, 3, "日本 e\u{301}x".as_bytes());
        let text = read(&screen);
        assert_eq!(text.value(), "日本 e\u{301}x");
        let lengths: Vec<usize> = text.rows[0].chars.iter().map(|c| c.len).collect();
        assert_eq!(lengths, vec![3, 3, 1, 3, 1]);
        assert_eq!(runs(&text, None)[0].character_lengths(), &[3, 3, 1, 3, 1]);
        let columns: Vec<u16> = text.rows[0].chars.iter().map(|c| c.col).collect();
        assert_eq!(columns, vec![0, 2, 4, 5, 6]);
        let (value, caret) = heard(&tree(&text));
        assert_eq!(value.as_deref(), Some("日本 e\u{301}x"));
        // The caret after "x", counted as a screen reader counts: in UTF-16.
        assert_eq!(caret.map(|(_, at)| at), Some(6));
    }

    #[test]
    fn a_hidden_cursor_leaves_no_caret_and_a_blank_screen_reads_as_nothing() {
        let hidden = screen(20, 4, b"hi\x1b[?25l");
        let text = read(&hidden);
        assert_eq!(text.caret, None);
        assert_eq!(heard(&tree(&text)), (Some("hi".to_string()), None));
        let blank = screen(20, 4, b"\x1b[?25l");
        let text = read(&blank);
        assert!(text.rows.is_empty());
        assert_eq!(heard(&tree(&text)).0, None);
    }

    #[test]
    fn the_caret_on_a_blank_row_keeps_that_row() {
        let screen = screen(20, 6, b"one\r\n\r\n\r\n");
        let text = read(&screen);
        assert_eq!(text.rows.len(), 4);
        assert_eq!(text.caret, Some((3, 0)));
        assert_eq!(text.value(), "one\n\n\n");
        assert_eq!(heard(&tree(&text)).1, Some((String::new(), 0)));
    }

    #[test]
    fn the_last_column_and_the_last_row_are_read() {
        let screen = screen(5, 2, b"abcd\r\nvwxyz");
        let text = read(&screen);
        assert_eq!(text.value(), "abcd\nvwxyz");
        // A row filled to its edge wraps only once the next char comes.
        assert!(!text.rows[1].wraps);
    }

    #[test]
    fn scrolling_back_reads_what_is_in_view() {
        let mut screen = screen(10, 2, b"one\r\ntwo\r\nthree");
        assert_eq!(read(&screen).value(), "two\nthree");
        screen.scroll(1);
        let text = read(&screen);
        assert_eq!(text.value(), "one\ntwo");
        // The cursor is below the view now.
        assert_eq!(text.caret, None);
    }

    #[test]
    fn new_output_changes_the_text_and_the_tree_follows() {
        let mut screen = screen(20, 4, b"$ ");
        let black = Rgb { r: 0, g: 0, b: 0 };
        let colors = Colors {
            fg: black,
            bg: black,
        };
        let before = read(&screen);
        let mut tree = tree(&before);
        screen.feed(b"echo hi\r\nhi\r\n$ ", &colors);
        let after = read(&screen);
        tree.update_and_process_changes(update(&after), &mut Quiet);
        assert_eq!(
            heard(&tree),
            (
                Some("$ echo hi\nhi\n$ ".to_string()),
                Some(("$ ".to_string(), 2))
            )
        );
    }

    #[test]
    fn words_start_after_blanks() {
        let text = read(&screen(30, 2, b"  git  status -s"));
        let node = &runs(&text, None)[0];
        assert_eq!(node.word_starts(), &[2, 7, 14]);
    }

    #[test]
    fn rows_get_boxes_in_device_pixels_when_the_grid_is_known() {
        let text = read(&screen(10, 3, "a日\r\nb".as_bytes()));
        // Where the terminal measured itself, in the window's own pixels.
        let cells = Cells {
            origin: point(Pixels::from(100.), Pixels::from(50.)),
            cell_w: Pixels::from(8.),
            line_h: Pixels::from(20.),
            scale: 2.,
        };
        let nodes = runs(&text, Some(cells));
        let first = nodes[0].bounds().unwrap();
        assert_eq!(
            (first.x0, first.y0, first.x1, first.y1),
            (200., 100., 248., 140.)
        );
        // "a", the wide char, then the line break after it.
        assert_eq!(nodes[0].character_positions(), Some(&[0., 16., 48.][..]));
        assert_eq!(nodes[0].character_widths(), Some(&[16., 32., 0.][..]));
        assert_eq!(nodes[1].bounds().unwrap().y0, 140.);
        assert!(runs(&text, None)[0].bounds().is_none());
    }

    #[test]
    fn the_caret_points_at_the_id_its_row_is_pushed_with() {
        let text = read(&screen(10, 3, b"ab\r\ncd"));
        let tree = subtree(&text, runs(&text, None), |i| NodeId(5 + i as u64));
        let ids: Vec<NodeId> = tree.runs.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [NodeId(5), NodeId(6)]);
        let at = TextPosition {
            node: NodeId(6),
            character_index: 2,
        };
        assert_eq!(
            tree.caret,
            Some(TextSelection {
                anchor: at,
                focus: at,
            })
        );
    }

    #[test]
    fn built_runs_are_reused_until_the_text_or_the_place_changes() {
        let place = |x: f32| {
            Some(Cells {
                origin: point(Pixels::from(x), Pixels::from(0.)),
                cell_w: Pixels::from(8.),
                line_h: Pixels::from(20.),
                scale: 1.,
            })
        };
        let first = Rc::new(text("a"));
        let mut built = Built::default();
        let at = |nodes: Vec<Node>| nodes[0].bounds().map(|b| b.x0);
        assert_eq!(at(built.runs(&first, place(0.))), Some(0.));
        assert_eq!(at(built.runs(&first, place(0.))), Some(0.));
        // The grid moved, a split or the sidebar: the boxes move with it.
        assert_eq!(at(built.runs(&first, place(40.))), Some(40.));
        let second = Rc::new(text("ab"));
        assert_eq!(built.runs(&second, place(40.))[0].value(), Some("ab"));
    }

    fn text(s: &str) -> ScreenText {
        read(&screen(20, 2, s.as_bytes()))
    }

    #[test]
    fn nothing_is_read_until_something_changes() {
        let now = Instant::now();
        let mut reading = Reading::default();
        assert_eq!(reading.next(now), Next::Read);
        reading.store(text("a"), now);
        assert_eq!(reading.next(now), Next::Keep);
        assert_eq!(reading.next(now + Duration::from_secs(60)), Next::Keep);
    }

    #[test]
    fn a_change_soon_after_a_read_waits_out_the_rest_of_the_interval() {
        let now = Instant::now();
        let mut reading = Reading::default();
        reading.store(text("a"), now);
        reading.changed();
        let soon = now + Duration::from_millis(100);
        assert_eq!(
            reading.next(soon),
            Next::Wait(READ_EVERY - Duration::from_millis(100))
        );
        assert_eq!(reading.next(now + READ_EVERY), Next::Read);
        reading.store(text("ab"), now + READ_EVERY);
        assert_eq!(reading.next(now + READ_EVERY), Next::Keep);
    }

    #[test]
    fn with_no_screen_reader_a_frame_reads_nothing_and_drops_what_was_kept() {
        let now = Instant::now();
        let mut reading = Reading::default();
        let (kept, _) = reading.frame(true, now, || text("a"));
        assert!(kept.is_some());
        let (none, redraw) = reading.frame(false, now, || panic!("read with no reader"));
        assert_eq!((none, redraw), (None, None));
        assert!(reading.text().is_none());
    }

    #[test]
    fn a_change_too_soon_asks_for_one_redraw_and_reads_when_it_comes() {
        let now = Instant::now();
        let mut reading = Reading::default();
        reading.frame(true, now, || text("a"));
        let soon = now + Duration::from_millis(100);
        reading.changed();
        let (kept, redraw) = reading.frame(true, soon, || panic!("read too soon"));
        assert_eq!(kept.unwrap().value(), "a");
        assert_eq!(redraw, Some(READ_EVERY - Duration::from_millis(100)));
        // More output before the wait is over: no second timer.
        reading.changed();
        let (_, again) = reading.frame(true, soon, || panic!("read too soon"));
        assert_eq!(again, None);
        reading.waited();
        let (read, _) = reading.frame(true, now + READ_EVERY, || text("ab"));
        assert_eq!(read.unwrap().value(), "ab");
    }

    #[test]
    fn the_same_text_again_keeps_the_old_one_and_forget_drops_it() {
        let now = Instant::now();
        let mut reading = Reading::default();
        let first = reading.store(text("a"), now);
        reading.changed();
        let again = reading.store(text("a"), now + READ_EVERY);
        assert!(std::rc::Rc::ptr_eq(&first, &again));
        let other = reading.store(text("b"), now + READ_EVERY * 2);
        assert!(!std::rc::Rc::ptr_eq(&first, &other));
        reading.forget();
        assert!(reading.text().is_none());
        assert_eq!(reading.next(now), Next::Read);
    }
}
