//! Colors files for `compare/differences.mjs`. Each line of the input names a file, and gets a line with its colors:
//! first those from when only some lines were ready, if that happened, then the final ones. The only argument is how
//! many lines to color first.

use std::io::{BufWriter, Write, stdin, stdout};

use paseo_highlight::{Highlighting, Language, Line, Step};
use serde_json::{Value, json};

fn main() -> std::io::Result<()> {
    let first_lines = std::env::args()
        .nth(1)
        .and_then(|count| count.parse().ok())
        .unwrap_or(0);
    let mut out = BufWriter::new(stdout().lock());
    for path in stdin().lines() {
        let path = path?;
        let code = std::fs::read_to_string(&path)?;
        let mut work = Highlighting::new(&code, Language::of_file(&path)).first_lines(first_lines);
        let mut results = Vec::new();
        while results.last().is_none_or(|(is_done, _)| !is_done) {
            match work.step() {
                Step::Working => {}
                Step::FirstLines(lines) => results.push((false, written(lines))),
                Step::Done(lines) => results.push((true, written(lines))),
            }
        }
        let results: Vec<Value> = results.into_iter().map(|(_, lines)| lines).collect();
        serde_json::to_writer(&mut out, &results)?;
        out.write_all(b"\n")?;
    }
    out.flush()
}

fn written(lines: Vec<Line>) -> Value {
    lines
        .into_iter()
        .map(|line| {
            line.into_iter()
                .map(|token| json!([token.text, token.styles.map(|styles| styles.to_string())]))
                .collect::<Value>()
        })
        .collect()
}
