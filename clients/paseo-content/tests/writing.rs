//! Writes in a text as with CodeMirror's keys.

use std::sync::Arc;
use std::time::Duration;

use paseo_content::source::Text;
use paseo_content::source::buffer::{Buffer, Change, Edit, Kind, Selection, Side, moved};
use paseo_content::source::commands::{self, Direction};
use paseo_highlight::Break;

use Direction::{Ahead, Back};

mod coding;

/// Without a language.
fn break_line(text: &Text, selection: Selection) -> Edit {
    coding::break_line(text, selection, &coding::syntax(text, None))
}

fn add_line(text: &Text, selection: Selection) -> Edit {
    let place = commands::below(text, selection);
    let indent = coding::indent(&coding::syntax(text, None), place, Break::One);
    commands::add_line(text, selection, indent)
}

/// `|` is the caret, and `[` where selecting began.
fn parsed(shown: &str) -> (Arc<Text>, Selection) {
    let place = |mark: char, other: char| {
        let at = shown.find(mark)?;
        Some(at - shown[..at].matches(other).count())
    };
    let head = place('|', '[').expect("a caret");
    let anchor = place('[', '|').unwrap_or(head);
    let text = Text::new(shown.replace(['|', '['], "").into());
    (Arc::new(text), Selection { anchor, head })
}

fn shown(text: &Text, selection: Selection) -> String {
    let mut shown = text.whole().to_owned();
    let mut marks = vec![(selection.head, '|')];
    if !selection.is_empty() {
        marks.push((selection.anchor, '['));
    }
    marks.sort_unstable();
    for (at, mark) in marks.into_iter().rev() {
        shown.insert(at, mark);
    }
    shown
}

fn buffer(from: &str) -> Buffer {
    let (text, selection) = parsed(from);
    let mut buffer = Buffer::new(text);
    buffer.select(selection);
    buffer
}

fn seen(buffer: &Buffer) -> String {
    shown(buffer.text(), buffer.selection())
}

/// What a key makes of it. Without a change it is `None`.
fn after(from: &str, command: impl FnOnce(&Text, Selection) -> Option<Edit>) -> Option<String> {
    let mut buffer = buffer(from);
    let edit = command(&buffer.text().clone(), buffer.selection())?;
    buffer.edit(edit, Duration::ZERO);
    let result = seen(&buffer);
    assert!(buffer.undo());
    assert_eq!(seen(&buffer), from, "it can be taken back");
    Some(result)
}

const fn at(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn steps_go_over_letters_and_words() {
    type Step = fn(&Text, usize, Direction) -> usize;
    let steps: [(Step, &str, Direction, &str); 11] = [
        (commands::beside_letter, "a|👩‍👧b", Ahead, "a👩‍👧|b"),
        (commands::beside_letter, "xe\u{301}|", Back, "x|e\u{301}"),
        (commands::beside_letter, "a\n|b", Back, "a|\nb"),
        (commands::beside_letter, "|a", Back, "|a"),
        (commands::beside_word, "|one two", Ahead, "one| two"),
        (commands::beside_word, "one|  two", Ahead, "one  two|"),
        (commands::beside_word, "a.b|()", Ahead, "a.b()|"),
        (commands::beside_word, "one two|", Back, "one |two"),
        (
            commands::beside_word,
            "one|\n\n  two",
            Ahead,
            "one\n\n  two|",
        ),
        (commands::word_to_delete, "one two  |", Back, "one two|  "),
        (commands::word_to_delete, "one two |", Back, "one |two "),
    ];
    for (step, from, direction, to) in steps {
        let (text, selection) = parsed(from);
        let end = step(&text, selection.head, direction);
        assert_eq!(shown(&text, Selection::at(end)), to, "from {from}");
    }
}

#[test]
fn deleting_takes_an_indent_at_once() {
    let press = |from| {
        after(from, |text, selection| {
            commands::delete(selection, commands::backspace(text, selection.head))
        })
    };
    assert_eq!(press("    |a").as_deref(), Some("  |a"));
    assert_eq!(press("   |a").as_deref(), Some("  |a"));
    assert_eq!(press("\t\t|a").as_deref(), Some("\t|a"));
    assert_eq!(press("a  |b").as_deref(), Some("a |b"));
    assert_eq!(press("a\n|b").as_deref(), Some("a|b"));
    assert_eq!(press("a[bc|d").as_deref(), Some("a|d"));
    assert_eq!(press("|a"), None);
}

#[test]
fn a_new_line_is_indented_as_the_one_before() {
    let press = |from| after(from, |text, at| Some(break_line(text, at))).unwrap();
    assert_eq!(press("  one|"), "  one\n  |");
    assert_eq!(press("  one|  two"), "  one\n  |two");
    assert_eq!(press("\tone[ and\nmore| two"), "\tone\n    | two");
    assert_eq!(press("one\n  |"), "one\n\n  |");
    let below = |from| after(from, |text, at| Some(add_line(text, at))).unwrap();
    assert_eq!(below("  o|ne\ntwo"), "  one\n  |\ntwo");
}

#[test]
fn lines_are_moved_copied_and_deleted() {
    let go = |from, direction| after(from, |text, at| commands::move_lines(text, at, direction));
    assert_eq!(go("a\nb|\nc", Ahead).as_deref(), Some("a\nc\nb|"));
    assert_eq!(go("a\nb|\nc", Back).as_deref(), Some("b|\na\nc"));
    assert_eq!(go("a\n[b\nc\n|d", Ahead).as_deref(), Some("a\nd\n[b\nc|"));
    assert_eq!(go("a|\nb", Back), None);
    assert_eq!(go("a\nb|", Ahead), None);
    let copy =
        |from, stays| after(from, |text, at| Some(commands::copy_lines(text, at, stays))).unwrap();
    assert_eq!(copy("a|b\nc", Ahead), "ab\na|b\nc");
    assert_eq!(copy("ab|\nc", Back), "ab|\nab\nc");
    let delete = |from, below| after(from, |text, at| commands::delete_lines(text, at, below));
    assert_eq!(delete("a|b\ncd\ne", 4).as_deref(), Some("c|d\ne"));
    assert_eq!(delete("ab\nc|d", 5).as_deref(), Some("ab|"));
    assert_eq!(delete("|", 0), None);
}

#[test]
fn selected_lines_are_indented() {
    let more = |from| after(from, commands::indent_more);
    assert_eq!(more("a|b\nc").as_deref(), Some("  a|b\nc"));
    assert_eq!(more("[a\nb\n|c").as_deref(), Some("  [a\n  b\n|c"));
    let less = |from| after(from, commands::indent_less);
    assert_eq!(less("   a|").as_deref(), Some(" a|"));
    assert_eq!(less("\ta|").as_deref(), Some("  a|"));
    assert_eq!(less("a|"), None);
}

#[test]
fn a_line_is_copied_without_being_selected() {
    let (text, selection) = parsed("one\ntw|o\nthree");
    let copied = commands::copied(&text, selection);
    assert_eq!((&*copied.text, copied.is_line), ("two", true));
    let cut = after("one\ntw|o\nthree", |_, at| Some(commands::cut(at, &copied)));
    assert_eq!(cut.as_deref(), Some("one\n|three"));
    let paste = |from, is_line| {
        after(from, |text, at| {
            Some(commands::paste(text, at, "two", is_line))
        })
    };
    assert_eq!(paste("a\nb|c", true).as_deref(), Some("a\ntwo\nb|c"));
    assert_eq!(paste("a\nb|c", false).as_deref(), Some("a\nbtwo|c"));
    assert_eq!(paste("a[b|", true).as_deref(), Some("atwo|"));
}

#[test]
fn letters_change_places() {
    let swap = |from| after(from, commands::swap_letters);
    assert_eq!(swap("a|bc").as_deref(), Some("ba|c"));
    assert_eq!(swap("ab|"), None);
    let split = after("a|b", |_, at| Some(commands::split_line(at)));
    assert_eq!(split.as_deref(), Some("a|\nb"));
}

#[test]
fn undo_takes_back_what_was_typed_without_a_pause() {
    let mut buffer = buffer("|");
    for (letter, time) in [("o", 0), ("n", 400), ("e", 800), ("x", 1400)] {
        buffer.write(None, letter, Kind::Typing, at(time));
    }
    buffer.write(None, "\n", Kind::Other, at(1500));
    // It follows at once, so it belongs to the new line.
    buffer.write(None, "y", Kind::Typing, at(1600));
    buffer.select(Selection::at(0));
    buffer.write(None, "z", Kind::Typing, at(1700));
    let mut states = vec![seen(&buffer)];
    while buffer.undo() {
        states.push(seen(&buffer));
    }
    assert_eq!(states, ["z|onex\ny", "|onex\ny", "onex|", "one|", "|"]);
    while buffer.redo() {}
    assert_eq!(seen(&buffer), "z|onex\ny");
    buffer.undo();
    buffer.write(None, "!", Kind::Typing, at(5000));
    assert!(!buffer.redo(), "something else was typed");
}

#[test]
fn an_input_method_is_undone_as_a_whole() {
    let mut buffer = buffer("[x|。");
    buffer.compose(None, "に", None, at(0));
    buffer.compose(None, "にほん", None, at(2000));
    assert_eq!(buffer.composing(), Some(0..9));
    buffer.compose(None, "日本語", Some(0..6), at(4000));
    assert_eq!(seen(&buffer), "[日本|語。");
    buffer.write(None, "日本", Kind::Composing, at(9000));
    assert_eq!(
        (seen(&buffer).as_str(), buffer.composing()),
        ("日本|。", None)
    );
    assert!(buffer.undo());
    assert_eq!(seen(&buffer), "[x|。");
}

#[test]
fn places_move_with_the_changes() {
    let changes = [Change::new(2..2, "ab"), Change::new(4..6, "x")];
    for (from, before, after) in [
        (1, 1, 1),
        (2, 2, 4),
        (3, 5, 5),
        (4, 6, 6),
        (5, 6, 7),
        (6, 7, 7),
        (9, 10, 10),
    ] {
        assert_eq!(moved(from, &changes, Side::Before), before, "{from}");
        assert_eq!(moved(from, &changes, Side::After), after, "{from}");
    }
}

/// `compare/writing-original.mjs` pressed the same keys in CodeMirror.
#[test]
fn the_keys_do_what_they_do_in_the_original() {
    let mut wrong = vec![];
    for line in include_str!("original-writing.jsonl").lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let (name, whole) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        // JavaScript counts in UTF-16.
        let place = |value: &serde_json::Value| {
            let mut units = value.as_u64().unwrap();
            let mut letters = whole.char_indices();
            loop {
                match letters.next() {
                    Some((at, _)) if units == 0 => return at,
                    Some((_, letter)) => units -= letter.len_utf16() as u64,
                    None => return whole.len(),
                }
            }
        };
        let text = Text::new(whole.into());
        let selection = Selection {
            anchor: place(&case[2]),
            head: place(&case[3]),
        };
        let units = |text: &str, at: usize| text[..at].encode_utf16().count();
        let head = selection.head;
        let goes = |to: usize| Some(serde_json::json!(units(whole, to)));
        let deletes = |to: usize| commands::delete(selection, to);
        let edit = match name {
            "wordLeft" | "wordRight" | "letterLeft" | "letterRight" => {
                let direction = if name.ends_with("Left") { Back } else { Ahead };
                let to = if name.starts_with("word") {
                    commands::beside_word(&text, head, direction)
                } else {
                    commands::beside_letter(&text, head, direction)
                };
                if goes(to).as_ref() != Some(&case[4]) {
                    wrong.push(format!("{line} not {:?}", goes(to)));
                }
                continue;
            }
            "deleteCharBackward" => deletes(commands::backspace(&text, head)),
            "deleteCharForward" => deletes(commands::beside_letter(&text, head, Ahead)),
            "deleteGroupBackward" => deletes(commands::word_to_delete(&text, head, Back)),
            "deleteGroupForward" => deletes(commands::word_to_delete(&text, head, Ahead)),
            "insertNewlineAndIndent" => Some(break_line(&text, selection)),
            "insertBlankLine" => Some(add_line(&text, selection)),
            "indentMore" => commands::indent_more(&text, selection),
            "indentLess" => commands::indent_less(&text, selection),
            "moveLineUp" => commands::move_lines(&text, selection, Back),
            "moveLineDown" => commands::move_lines(&text, selection, Ahead),
            "copyLineUp" => Some(commands::copy_lines(&text, selection, Back)),
            "copyLineDown" => Some(commands::copy_lines(&text, selection, Ahead)),
            "splitLine" => Some(commands::split_line(selection)),
            "transposeChars" => commands::swap_letters(&text, selection),
            "selectLine" => Some(Edit {
                changes: vec![],
                selection: commands::select_line(&text, selection),
                kind: Kind::Other,
            }),
            other => panic!("nothing is called {other}"),
        };
        let mut buffer = Buffer::new(Arc::new(text));
        buffer.select(selection);
        if let Some(edit) = edit {
            buffer.edit(edit, Duration::ZERO);
        }
        let (after, at) = (buffer.text().whole(), buffer.selection());
        let seen = serde_json::json!([after, units(after, at.anchor), units(after, at.head)]);
        let expected = if case[4].is_null() {
            serde_json::json!([whole, case[2], case[3]])
        } else {
            case[4].clone()
        };
        if seen != expected {
            wrong.push(format!("{line} not {seen}"));
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}
