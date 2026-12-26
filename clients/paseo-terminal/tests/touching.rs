//! Selecting with a finger. The numbers are those of the tests of `terminal-selection` and
//! `terminal-selection-controller` in Paseo where they have the same case.

use std::time::Duration;

use paseo_terminal::keyboard::System;
use paseo_terminal::shared::SharedEngine;
use paseo_terminal::size::Size;
use paseo_terminal::terminal::Terminal;
use paseo_terminal::touching::{End, Handle, Place};

const NOW: Duration = Duration::from_secs(1);
const STEP: Duration = Duration::from_millis(100);

/// Cells of 10 by 20 points.
fn terminal(rows: u16, columns: u16, output: &str) -> Terminal<SharedEngine> {
    let engine = SharedEngine::new(Size::new(rows.into(), columns.into()).unwrap(), 100);
    let mut terminal = Terminal::new(engine, System::Mac, (10., 20.));
    terminal.write(output.as_bytes(), NOW);
    terminal
}

fn at(x: f64, y: f64) -> Place {
    Place { x, y }
}

/// The middle of a cell.
fn cell(row: usize, column: usize) -> Place {
    at(column as f64 * 10. + 5., row as f64 * 20. + 10.)
}

fn grip(terminal: &Terminal<SharedEngine>, end: End) -> Handle {
    let all = terminal.handles().into_iter();
    all.into_iter().find(|handle| handle.end == end).unwrap()
}

/// Takes the grip of an end, and brings that end to the left side of a cell.
fn drag(terminal: &mut Terminal<SharedEngine>, end: End, row: usize, column: usize) {
    let handle = grip(terminal, end);
    assert!(terminal.take_handle(handle.grip));
    let to = cell(row, column);
    let from = handle.line;
    let by = at(to.x - 5. - from.x, to.y - 10. - from.y);
    let finger = at(handle.grip.x + by.x, handle.grip.y + by.y);
    terminal.move_finger(finger, NOW);
    terminal.lift_finger();
}

#[test]
fn a_finger_that_rests_selects_a_word() {
    let mut terminal = terminal(4, 20, "see (src/a.rs:3) now\r\nab");
    for (row, column, word) in [
        (0, 6, "src/a.rs:3"),
        (0, 0, "see"),
        (0, 3, ""),
        (1, 1, "ab"),
    ] {
        terminal.rest_finger(cell(row, column));
        assert!(terminal.is_touched());
        assert_eq!(terminal.selected_text(), word);
        terminal.lift_finger();
    }
    // The cell of a space is selected all the same.
    terminal.rest_finger(cell(3, 9));
    assert_eq!(terminal.handles().len(), 2);
    terminal.deselect();
    assert!(!terminal.has_selection());
}

#[test]
fn a_finger_goes_on_from_the_word() {
    let mut terminal = terminal(4, 20, "one two three\r\nfour five");
    terminal.rest_finger(cell(0, 5));
    // It still rests.
    terminal.move_finger(at(61., 12.), NOW);
    assert_eq!(terminal.selected_text(), "two");
    terminal.move_finger(cell(1, 2), NOW);
    assert_eq!(terminal.selected_text(), "two three\nfou");
    // It is not by words, and the end of the first word is free.
    terminal.move_finger(cell(0, 1), NOW);
    assert_eq!(terminal.selected_text(), "ne t");
}

#[test]
fn handles_move_one_end() {
    let mut terminal = terminal(4, 20, "one two three\r\nfour five");
    terminal.rest_finger(cell(0, 5));
    terminal.lift_finger();
    drag(&mut terminal, End::Last, 1, 4);
    assert_eq!(terminal.selected_text(), "two three\nfour");
    drag(&mut terminal, End::First, 0, 8);
    assert_eq!(terminal.selected_text(), "three\nfour");
    // An end that passes the other one begins beside its cell.
    drag(&mut terminal, End::First, 1, 9);
    assert_eq!(terminal.selected_text(), " five");
    drag(&mut terminal, End::Last, 1, 1);
    assert_eq!(terminal.selected_text(), "our");
    assert!(!terminal.take_handle(cell(0, 19)), "too far away");
}

#[test]
fn grips_stay_in_the_terminal() {
    let mut terminal = terminal(4, 10, "ab cdefghi\r\n\r\n\r\nabcdefghij");
    terminal.rest_finger(cell(0, 0));
    let first = grip(&terminal, End::First);
    assert_eq!((first.line, first.grip), (at(0., 0.), at(9., 29.)));
    assert!(!first.is_left && !first.is_above);
    let last = grip(&terminal, End::Last);
    assert_eq!((last.line, last.grip), (at(20., 0.), at(29., 29.)));
    terminal.rest_finger(cell(0, 5));
    assert!(grip(&terminal, End::First).is_left);
    assert!(grip(&terminal, End::Last).is_left, "at the right edge");
    terminal.rest_finger(cell(3, 5));
    let last = grip(&terminal, End::Last);
    assert!(last.is_above);
    assert_eq!(last.grip, at(91., 51.));
}

#[test]
fn it_scrolls_while_the_finger_is_at_an_edge() {
    let lines: Vec<_> = (0..10).map(|line| format!("line{line}")).collect();
    let mut terminal = terminal(4, 10, &lines.join("\r\n"));
    let first = |terminal: &Terminal<SharedEngine>| terminal.scroll().row();
    assert_eq!(first(&terminal), 6);
    terminal.rest_finger(cell(1, 2));
    assert_eq!(terminal.selected_text(), "line7");
    // A finger that only rests scrolls nothing.
    terminal.tick(NOW + STEP * 9);
    assert_eq!(first(&terminal), 6);
    terminal.move_finger(at(25., 5.), NOW);
    terminal.tick(NOW + STEP / 2);
    assert_eq!(first(&terminal), 6);
    terminal.tick(NOW + STEP);
    terminal.tick(NOW + STEP * 2);
    assert_eq!(first(&terminal), 4);
    assert_eq!(terminal.selected_text(), "ne4\nline5\nline6\nl");
    terminal.lift_finger();
    terminal.tick(NOW + STEP * 3);
    assert_eq!(first(&terminal), 4);
}

#[test]
fn wide_characters_are_selected_as_a_whole() {
    let mut terminal = terminal(4, 20, "a日本b");
    terminal.rest_finger(cell(0, 0));
    terminal.lift_finger();
    assert_eq!(terminal.selected_text(), "a日本b");
    drag(&mut terminal, End::First, 0, 2);
    assert_eq!(terminal.selected_text(), "日本b");
    drag(&mut terminal, End::Last, 0, 4);
    assert_eq!(terminal.selected_text(), "日本");
    assert_eq!(terminal.situation(NOW).selected[0], 1..5);
}

#[test]
fn a_line_that_was_too_long_is_copied_whole() {
    let mut terminal = terminal(4, 10, "0123456789abc\r\nd   \r\ne");
    terminal.rest_finger(cell(0, 0));
    terminal.move_finger(cell(3, 0), NOW);
    assert_eq!(terminal.selected_text(), "0123456789abc\nd\ne");
}

#[test]
fn what_a_finger_selected_stays_until_its_rows_are_gone() {
    let mut terminal = terminal(4, 10, "one\r\ntwo\r\n");
    let select = |terminal: &mut Terminal<SharedEngine>| {
        terminal.rest_finger(cell(0, 0));
        terminal.lift_finger();
        assert!(terminal.is_touched());
    };
    select(&mut terminal);
    terminal.typed("x".into(), NOW);
    terminal.write(b"\x1b[?1000h more\r\n", NOW);
    assert_eq!(terminal.selected_text(), "one");
    terminal.write("\r\n".repeat(200).as_bytes(), NOW);
    assert!(!terminal.is_touched());

    select(&mut terminal);
    terminal.resize(Size::new(4, 12).unwrap(), NOW);
    assert!(!terminal.is_touched());
    select(&mut terminal);
    terminal.write(b"\x1b[?1049h", NOW);
    assert!(!terminal.is_touched());
}
