//! Searches in the same output as xterm.js did for clients/compare/record-search.mjs.

use std::time::Duration;

use paseo_terminal::engine::Engine;
use paseo_terminal::keyboard::System;
use paseo_terminal::search::Way;
use paseo_terminal::shared::SharedEngine;
use paseo_terminal::size::Size;
use paseo_terminal::terminal::Terminal;
use serde_json::{Value, json};

#[test]
fn it_finds_what_the_original_finds() {
    compare(include_str!("original-search.jsonl"));
}

#[test]
#[ignore = "needs a new record, which clients/compare/record-search.mjs makes"]
fn it_finds_what_the_original_finds_in_new_outputs() {
    let file = std::env::var("PASEO_SEARCH").expect("the file of record-search.mjs");
    compare(&std::fs::read_to_string(file).unwrap());
}

fn compare(record: &str) {
    let mut wrong = vec![];
    let mut count = 0;
    for line in record.lines() {
        let story: Value = serde_json::from_str(line).unwrap();
        count += 1;
        if let Err(why) = play(&story) {
            wrong.push(why);
        }
    }
    let some = wrong.iter().take(6).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} of {count}\n{}",
        wrong.len(),
        some.join("\n\n")
    );
}

fn play(story: &Value) -> Result<(), String> {
    let size = |size: &Value| Size::new(number(&size[1]) as u32, number(&size[0]) as u32).unwrap();
    let engine = SharedEngine::new(size(&story["size"]), number(&story["history"]));
    let mut terminal = Terminal::new(engine, System::Other, (8., 15.));
    let mut now = Duration::ZERO;
    let steps = story["steps"].as_array().unwrap();
    let mut moved = false;
    // The record ends where the original fails.
    for (index, (step, seen)) in steps
        .iter()
        .zip(story["seen"].as_array().unwrap())
        .enumerate()
    {
        if let Some(output) = step["write"].as_str() {
            terminal.write(output.as_bytes(), now);
        } else if let Some(text) = step["search"].as_str() {
            let way = match step["way"].as_str().unwrap() {
                "next" => Way::Down,
                _ => Way::Up,
            };
            terminal.search(text, way, now);
        } else if let Some(place) = step["select"].as_array() {
            let [column, row, cells] = [0, 1, 2].map(|at| number(&place[at]));
            terminal.select(row, column, cells);
        } else if let Some(rows) = step["scroll"].as_i64() {
            terminal.scroll_by(rows as isize, now);
        } else if step["resize"].is_array() {
            terminal.resize(size(&step["resize"]), now);
        } else if step["stop"].is_boolean() {
            terminal.stop_search();
        } else {
            now += Duration::from_millis(300);
            terminal.tick(now);
        }
        let found = see(&terminal);
        let mut expected = seen.clone();
        let first = seen["row"].as_i64().unwrap();
        let view = first..first + i64::from(terminal.engine().size().rows());
        // Until it searches again, the marks go where the original thinks that their rows went.
        moved = (moved || step["resize"].is_array()) && !step["wait"].is_boolean();
        if moved {
            expected["marks"] = found["marks"].clone();
        }
        let marks = expected["marks"].as_array_mut().unwrap();
        marks.retain(|mark| view.contains(&mark[0].as_i64().unwrap()) && mark[2] != 0);
        marks.sort_by_key(order);
        if found != expected {
            return Err(format!(
                "{story}\nafter {index}, {step}:\n  {found}\n  {expected}",
                story = json!([story["size"], story["history"], story["steps"]])
            ));
        }
    }
    Ok(())
}

/// The original has them in the order of their rows only.
fn order(mark: &Value) -> (Option<bool>, usize, usize) {
    (mark[3].as_bool(), number(&mark[0]), number(&mark[1]))
}

fn see(terminal: &Terminal<SharedEngine>) -> Value {
    let found = terminal.found();
    let chosen = found.chosen.map_or(-1, |chosen| chosen as i64);
    let selected = terminal.selected();
    let row = terminal.scroll().row();
    let marks = terminal.marks().into_iter().map(|mark| {
        let columns = mark.columns;
        json!([row + mark.row, columns.start, columns.len(), mark.chosen])
    });
    let mut marks: Vec<_> = marks.collect();
    marks.sort_by_key(order);
    json!({
        "found": [chosen, found.total],
        "selected": selected.map(|(start, end)| [start.row, start.column, end.row, end.column]),
        "row": row,
        "marks": marks,
    })
}

fn number(value: &Value) -> usize {
    value.as_u64().unwrap_or_else(|| panic!("{value}")) as usize
}
