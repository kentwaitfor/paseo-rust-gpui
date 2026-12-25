//! Finds the links in the same output as xterm.js did for clients/compare/record-links.mjs.

use std::ops::Range;

use paseo_terminal::engine::Engine;
use paseo_terminal::links::Link;
use paseo_terminal::shared::SharedEngine;
use paseo_terminal::size::Size;
use serde_json::Value;

#[test]
fn it_finds_the_links_of_the_original() {
    compare(include_str!("original-links.jsonl"));
}

#[test]
#[ignore = "needs a new record, which clients/compare/record-links.mjs makes"]
fn it_finds_the_links_of_the_original_in_new_outputs() {
    let file = std::env::var("PASEO_LINKS").expect("the file of record-links.mjs");
    compare(&std::fs::read_to_string(file).unwrap());
}

fn compare(record: &str) {
    let mut wrong = vec![];
    for line in record.lines() {
        let story: Value = serde_json::from_str(line).unwrap();
        let [columns, rows] = [0, 1].map(|side| number(&story["size"][side]));
        let size = Size::new(rows as u32, columns as u32).unwrap();
        let mut engine = SharedEngine::new(size, 1000);
        engine.write(story["output"].as_str().unwrap().as_bytes());
        for row in 0..engine.history() + rows {
            let of_row = |found: &&Value| number(&found["row"]) == row;
            let expected = story["links"].as_array().unwrap().iter().find(of_row);
            for column in 0..columns {
                let expected = expected.and_then(|found| {
                    let link = usize::try_from(found["cells"][column].as_i64().unwrap()).ok()?;
                    Some(read(&found["links"][link], columns))
                });
                let link = Link::at(&engine, row, column);
                let found = link.map(|link| (cells(&link, columns), link.address));
                if found != expected {
                    let output = &story["output"];
                    wrong.push(format!(
                        "{output} {columns} at {row}, {column}:\n  {found:?}\n  {expected:?}"
                    ));
                }
            }
        }
    }
    let some = wrong.iter().take(8).cloned().collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), some.join("\n"));
}

type Cells = Vec<(usize, Range<usize>)>;

fn cells(link: &Link, columns: usize) -> Cells {
    let rows = link.in_view(0..1200, columns).into_iter().enumerate();
    rows.filter(|(_, columns)| !columns.is_empty()).collect()
}

fn read(link: &Value, columns: usize) -> (Cells, String) {
    let [start, end] = ["start", "end"].map(|side| [0, 1].map(|index| number(&link[side][index])));
    let rows = (start[0]..=end[0]).map(|row| {
        let from = if row == start[0] { start[1] } else { 0 };
        let to = if row == end[0] { end[1] } else { columns };
        (row, from..to)
    });
    let rows = rows.filter(|(_, columns)| !columns.is_empty()).collect();
    (rows, link["text"].as_str().unwrap().into())
}

fn number(value: &Value) -> usize {
    value.as_u64().unwrap() as usize
}
