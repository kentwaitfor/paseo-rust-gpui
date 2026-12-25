//! Runs terminals from a file, for `compare/fuzz.mjs`: one JSON list of steps in, what came out of
//! each on standard output.

use paseo_screen::{Event, Palette, Rio, Screen, Size, line_text};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Case {
    columns: u16,
    rows: u16,
    history: usize,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Step {
    Write(String),
    Resize(u16, u16),
}

fn main() {
    let path = std::env::args().nth(1).expect("the file with the cases");
    let text = std::fs::read_to_string(path).expect("a file");
    let cases: Vec<Case> = serde_json::from_str(&text).expect("a list of cases");
    let outcomes: Vec<_> = cases.iter().map(run).collect();
    println!("{}", json!(outcomes));
}

fn run(case: &Case) -> serde_json::Value {
    let size = Size::new(case.columns, case.rows);
    let mut screen: Screen<Rio> = Screen::new(size, case.history, Palette::default());
    let mut replies = String::new();
    for step in &case.steps {
        match step {
            Step::Write(output) => {
                for event in screen.write(output.as_bytes()) {
                    if let Event::Reply(reply) = event {
                        replies.push_str(&reply);
                    }
                }
            }
            Step::Resize(columns, rows) => screen.resize(Size::new(*columns, *rows)),
        }
    }
    use paseo_screen::{Engine, Lines};
    let lines = screen.engine().lines();
    let texts: Vec<_> = (0..lines.count())
        .map(|line| json!([lines.continues(line), line_text(&lines, line)]))
        .collect();
    json!({ "output": screen.save(None).output, "lines": texts, "replies": replies })
}
