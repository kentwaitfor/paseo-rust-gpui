//! What an editor asks about code. `clients/paseo-content/tests/syntax.rs` compares much more of it with the original.

use paseo_highlight::{Break, Element, Indent, Language, Part, Syntax};

fn syntax(code: &str, file: &str) -> Syntax {
    Syntax::read_unless(code, Language::of_file(file), || false).expect("nobody cancels it")
}

/// The marked parts, and whether they belong together.
fn marked<'code>(code: &'code str, file: &str, caret: usize) -> Option<(Vec<&'code str>, bool)> {
    let found = syntax(code, file).brackets(caret)?;
    let parts = [found.near].into_iter().chain(found.other);
    Some((parts.map(|range| &code[range]).collect(), found.is_pair))
}

#[test]
fn brackets_in_a_text_do_not_go_with_code() {
    let code = "é(\")\", [1]);";
    assert_eq!(
        syntax(code, "a.ts").brackets(2).unwrap().other,
        Some(11..12)
    );
    assert_eq!(marked(code, "a.ts", 2), Some((vec!["(", ")"], true)));
    // Without a language, the first one is taken.
    assert_eq!(syntax(code, "a.txt").brackets(2).unwrap().other, Some(4..5));
    assert_eq!(marked("(]", "a.txt", 0), Some((vec!["(", "]"], false)));
    assert_eq!(marked("(", "a.ts", 1), Some((vec!["("], false)));
    assert_eq!(
        marked("<b>x</b>", "a.html", 1),
        Some((vec!["<", ">"], true))
    );
    assert_eq!(marked("a b", "a.ts", 1), None);
}

#[test]
fn lines_are_indented_after_what_is_around_them() {
    let code = "  f(a,\n  b) {}";
    let ts = syntax(code, "a.ts");
    // Below the first argument.
    let below = Indent::After {
        code: 0..4,
        steps: 0,
    };
    assert_eq!(ts.indent(6, Break::One), below);
    assert_eq!(ts.between_brackets(13), Some(13..13));
    assert_eq!(syntax(code, "a.txt").indent(6, Break::One), Indent::Same);
    let block = syntax("  if (a) { }", "a.ts");
    assert_eq!(block.between_brackets(10), Some(10..11));
    let more = Indent::After {
        code: 0..2,
        steps: 1,
    };
    assert_eq!(block.indent(10, Break::Two), more);
}

#[test]
fn a_place_is_in_a_comment_or_a_text() {
    let parts = |code: &str, file: &str, places: &[usize]| {
        let syntax = syntax(code, file);
        let parts = places.iter().map(|place| syntax.part(*place));
        parts.collect::<Vec<_>>()
    };
    let expected = [Part::Other, Part::Text, Part::Other, Part::Comment];
    assert_eq!(parts("f(\"a\"); // b", "a.ts", &[2, 3, 5, 9]), expected);
    assert_eq!(parts("x = 'ab' # c", "a.sh", &[4, 6, 8, 11]), expected);
    assert_eq!(parts("\"a\"", "a.txt", &[1]), [Part::Other]);
}

#[test]
fn an_element_is_what_is_between_two_tags() {
    let code = "<p>é<b>x</b><br></p>";
    let element = |place| syntax(code, "a.html").element(place);
    let outer = Element {
        open: 0..3,
        close: 17..21,
    };
    let inner = Element {
        open: 5..8,
        close: 9..13,
    };
    assert_eq!(element(8), Some(inner.clone()));
    // Before a tag, it is about that one.
    assert_eq!(element(5), Some(inner));
    assert_eq!(element(3), Some(outer.clone()));
    assert_eq!(element(15), Some(outer));
    assert_eq!(syntax(code, "a.ts").element(8), None);
}

#[test]
fn the_other_bracket_is_known_from_both_sides() {
    let ts = syntax("f(a[1])", "a.ts");
    assert_eq!(ts.beyond_bracket(1, true), Some(6..7));
    assert_eq!(ts.beyond_bracket(7, false), Some(1..2));
    assert_eq!(ts.beyond_bracket(1, false), None);
}

#[test]
fn reading_can_be_given_up() {
    let read = Syntax::read_unless("let a;", Language::of_file("a.ts"), || true);
    assert!(read.is_none());
}
