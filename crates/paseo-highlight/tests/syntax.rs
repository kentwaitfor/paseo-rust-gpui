//! What an editor asks about code. `clients/paseo-content/tests/syntax.rs` compares much more of it with the original.

use paseo_highlight::{Break, Indent, Language, Syntax};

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
fn reading_can_be_given_up() {
    let read = Syntax::read_unless("let a;", Language::of_file("a.ts"), || true);
    assert!(read.is_none());
}
