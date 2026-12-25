//! Finds the paths in the same output as the original app did for clients/compare/record-paths.mjs.

use std::ops::Range;

use paseo_terminal::engine::Engine;
use paseo_terminal::paths::{links, paths};
use paseo_terminal::shared::SharedEngine;
use paseo_terminal::size::Size;
use serde::Deserialize;

#[derive(Deserialize)]
struct Story {
    size: (u32, u32),
    output: String,
    links: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    row: usize,
    links: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    text: String,
    start: (usize, usize),
    end: (usize, usize),
}

impl Found {
    fn cells(&self, columns: usize) -> Vec<Range<usize>> {
        let of_row = |row| match (row == self.start.0, row == self.end.0) {
            _ if !(self.start.0..=self.end.0).contains(&row) => 0..0,
            (true, true) => self.start.1..self.end.1,
            (true, false) => self.start.1..columns,
            (false, true) => 0..self.end.1,
            (false, false) => 0..columns,
        };
        (0..1200).map(of_row).collect()
    }
}

#[test]
fn it_finds_the_paths_of_the_original() {
    compare(include_str!("original-paths.jsonl"));
}

#[test]
#[ignore = "needs a new record, which clients/compare/record-paths.mjs makes"]
fn it_finds_the_paths_of_the_original_in_new_outputs() {
    let file = std::env::var("PASEO_PATHS").expect("the file of record-paths.mjs");
    compare(&std::fs::read_to_string(file).unwrap());
}

fn compare(record: &str) {
    let mut wrong = vec![];
    for line in record.lines() {
        let mut story: Story = serde_json::from_str(line).unwrap();
        let (columns, rows) = story.size;
        let mut engine = SharedEngine::new(Size::new(rows, columns).unwrap(), 1000);
        engine.write(story.output.as_bytes());
        for row in 0..engine.history() + rows as usize {
            let recorded = story.links.iter_mut().find(|found| found.row == row);
            let expected = recorded.map_or(vec![], |found| std::mem::take(&mut found.links));
            let expected = expected.into_iter().map(|found| {
                let cells = found.cells(columns as usize);
                (found.text, cells)
            });
            let expected = expected.collect::<Vec<_>>();
            // The same rule as in the recorder.
            let leads = |path: &str| !path.encode_utf16().count().is_multiple_of(4);
            let found = links(&paths(&engine, row), leads).into_iter();
            let found = found.map(|link| {
                let cells = link.in_view(0..1200, columns as usize);
                (link.address, cells)
            });
            let found = found.collect::<Vec<_>>();
            if found != expected {
                let output = &story.output;
                wrong.push(format!(
                    "{output:?} {columns} at {row}:\n  {}\n  {}",
                    short(&found),
                    short(&expected)
                ));
            }
        }
    }
    let some = wrong.iter().take(6).cloned().collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), some.join("\n"));
}

fn short(links: &[(String, Vec<Range<usize>>)]) -> String {
    let links = links.iter().map(|(path, cells)| {
        let cells = cells.iter().enumerate();
        let cells = cells.filter(|(_, columns)| !columns.is_empty());
        format!("{path} {:?}", cells.collect::<Vec<_>>())
    });
    links.collect::<Vec<_>>().join(", ")
}
