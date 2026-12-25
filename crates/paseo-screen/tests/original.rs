//! Compares with what Paseo's own terminal did with the same output. `compare/record.mjs` records
//! it, and `compare/fuzz.mjs` compares with much more.

use paseo_screen::{Engine, Lines, Palette, Rio, Screen, Size, line_text};
use serde::Deserialize;

#[derive(Deserialize)]
struct Recording {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    group: String,
    columns: u16,
    rows: u16,
    history: usize,
    steps: Vec<Step>,
    output: String,
    lines: Vec<(bool, String)>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Step {
    Write(String),
    Resize(u16, u16),
}

fn recorded() -> Vec<Case> {
    let recording: Recording =
        serde_json::from_str(include_str!("original.json")).expect("a recording is JSON");
    assert!(!recording.cases.is_empty());
    recording.cases
}

/// Runs the steps, with the output cut into pieces of this many bytes.
fn run(case: &Case, piece: usize) -> Screen<Rio> {
    let size = Size::new(case.columns, case.rows);
    let mut screen = Screen::new(size, case.history, Palette::default());
    for step in &case.steps {
        match step {
            Step::Write(output) => {
                for piece in output.as_bytes().chunks(piece) {
                    screen.write(piece);
                }
            }
            Step::Resize(columns, rows) => screen.resize(Size::new(*columns, *rows)),
        }
    }
    screen
}

#[test]
fn it_shows_and_saves_the_same() {
    for case in recorded() {
        let mut screen = run(&case, usize::MAX);
        let lines = screen.engine().lines();
        let texts: Vec<_> = (0..lines.count())
            .map(|line| (lines.continues(line), line_text(&lines, line)))
            .collect();
        let what = format!("{}: {:?}", case.group, case.steps);
        assert_eq!(texts, case.lines, "{what}");
        assert_eq!(screen.save(None).output, case.output, "{what}");
    }
}

#[test]
fn it_does_not_matter_how_the_output_is_cut() {
    for case in recorded() {
        for piece in [1, 2, 3, 5] {
            let output = run(&case, piece).save(None).output;
            assert_eq!(output, case.output, "{:?} by {piece}", case.steps);
        }
    }
}

#[test]
fn saving_changes_nothing() {
    for case in recorded() {
        let mut screen = run(&case, usize::MAX);
        screen.save(Some(1));
        assert_eq!(screen.save(None).output, case.output, "{:?}", case.steps);
    }
}
