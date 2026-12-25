//! What somebody notices of a page of changes. `preparation.rs` compares all its places with the original's.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_content::changes::Kind;
use paseo_content::diff::{
    Arrangement, Body, Change, Document, File, HEADER, Hit, Hunk, Line, Position, Ruler, Selection,
    Setting, Span,
};

const LETTER: f64 = 7.;
const LINE: f64 = 18.;
const VIEW: f64 = 200.;

struct Even;

impl Ruler for Even {
    fn width(&self, text: &str) -> f64 {
        text.chars().count() as f64 * LETTER
    }
}

fn file(path: &str, lines: &[(Kind, &str)]) -> Arc<File> {
    let span = Span { start: 1, count: 1 };
    let line = |(kind, text): &(Kind, &str)| Line {
        kind: *kind,
        text: (*text).to_owned(),
        pieces: Vec::new(),
    };
    let hunk = Hunk {
        old: span,
        new: span,
        lines: lines.iter().map(line).collect(),
    };
    Arc::new(File {
        path: path.to_owned(),
        old_path: None,
        change: Change::Modified,
        additions: 0,
        deletions: 0,
        body: Body::Hunks(vec![hunk]),
    })
}

fn files() -> [Arc<File>; 2] {
    let context = (Kind::Context, "same");
    let changed = [
        (Kind::Header, "@@ -1 +1 @@"),
        (Kind::Removed, "old one"),
        (Kind::Added, "my\tone"),
        (Kind::Added, "new two"),
        context,
    ];
    let many = [context; 40];
    [file("a.rs", &changed), file("b.rs", &many)]
}

fn document(arrangement: Arrangement, collapsed: &[&str], before: Option<Document>) -> Document {
    let setting = Setting {
        arrangement,
        wraps: false,
        width: 600.,
        size: 12.,
        line_height: LINE,
    };
    let collapsed: HashSet<_> = collapsed.iter().map(ToString::to_string).collect();
    let mut document = Document::new(&files(), &collapsed, setting, &Even, before);
    document.settle_at(&mut 0., VIEW, None, &Even);
    document
}

fn position(document: &Document, row: f64, x: f64) -> Position {
    match document.hit(x, HEADER + (row + 0.5) * LINE, 0., 0.) {
        Some(Hit::Text { position, .. }) => position,
        hit => panic!("{hit:?} is no text"),
    }
}

#[test]
fn a_selection_of_one_side_leaves_out_the_other() {
    let document = document(Arrangement::Split, &[], None);
    let end = |row| position(&document, row, 599.);
    let selection = Selection {
        anchor: Position { at: 0, ..end(1.) },
        head: end(3.),
    };
    assert_eq!(document.copied(&selection), "my\tone\nnew two\nsame");
    let all = document.all(None).expect("text");
    assert!(
        document
            .copied(&all)
            .starts_with("my\tone\nnew two\nsame\nsame")
    );
}

#[test]
fn unified_lines_are_copied_as_they_stand() {
    let document = document(Arrangement::Unified, &[], None);
    let selection = Selection {
        anchor: position(&document, 0., 0.),
        head: position(&document, 2., 28. + 8. + 2. * LETTER),
    };
    assert_eq!(document.copied(&selection), "@@ -1 +1 @@\nold one\nmy");
}

#[test]
fn a_tab_is_as_wide_as_the_spaces_to_its_next_place() {
    let document = document(Arrangement::Unified, &[], None);
    let row = &document.sections()[0].rows[2];
    let cell = row.cells().and_then(|cells| cells.get(0)).expect("a line");
    assert_eq!(cell.fragments()[0].text, "my  one");
    assert_eq!(cell.number, Some(1));
}

#[test]
fn the_header_of_a_file_stays_in_place_when_the_file_is_closed() {
    let open = document(Arrangement::Unified, &[], None);
    let top = open.sections()[1].top;
    let scroll = top + 300.;
    assert_eq!(open.header_top(1, scroll), scroll);
    let held = open.hold(scroll);
    let closed = document(Arrangement::Unified, &["b.rs"], Some(open));
    assert_eq!(closed.scroll_after(&held), top);
}

#[test]
fn what_is_read_stays_in_place_from_unified_to_split() {
    let unified = document(Arrangement::Unified, &[], None);
    let scroll = unified.sections()[1].body() + 10. * LINE + 5.;
    let held = unified.hold(scroll);
    let split = document(Arrangement::Split, &[], Some(unified));
    // Two changed lines are next to each other now, and the lines without a header get one.
    assert_eq!(split.scroll_after(&held), scroll);
}
