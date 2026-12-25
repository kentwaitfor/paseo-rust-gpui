//! Repeats what clients/compare/record-mouse.mjs did with xterm.js: the same has to be in view,
//! selected and sent.

use std::time::Duration;

use paseo_terminal::engine::{Engine, Modes};
use paseo_terminal::keyboard::{Modifiers, System};
use paseo_terminal::mouse::{Button, Encoding, Tracking};
use paseo_terminal::screen::{Cell, Cursor, Row, Text, Width};
use paseo_terminal::scrolling::DRAG_INTERVAL;
use paseo_terminal::size::Size;
use paseo_terminal::terminal::{Mouse, Terminal, Turn};
use serde_json::{Value, json};

#[test]
fn the_mouse_does_the_same_as_in_the_original() {
    compare(include_str!("original-mouse.jsonl"));
}

#[test]
#[ignore = "needs a new record, which clients/compare/record-mouse.mjs makes"]
fn the_mouse_does_the_same_in_new_stories() {
    let file = std::env::var("PASEO_MOUSE").expect("the file of record-mouse.mjs");
    compare(&std::fs::read_to_string(file).unwrap());
}

fn compare(record: &str) {
    let mut wrong = vec![];
    for (number, story) in record.lines().enumerate() {
        let story: Value = serde_json::from_str(story).unwrap();
        if let Err(difference) = play(&story) {
            wrong.push(format!("story {number}: {difference}\n"));
        }
    }
    let some = wrong.iter().take(10).map(String::as_str);
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        some.collect::<String>()
    );
}

fn play(story: &Value) -> Result<(), String> {
    let system = if flag(&story["mac"]) {
        System::Mac
    } else {
        System::Other
    };
    let cell = pair(&story["first"]["cell"]);
    let first = Played::read(&story["first"]);
    let next = [&first].into_iter().cloned().chain(
        list(&story["steps"])
            .iter()
            .filter(|step| step.get("output").is_some())
            .map(|step| Played::read(&step["output"])),
    );
    let mut nexts: Vec<Played> = next.collect();
    nexts.reverse();
    let now = nexts.pop().unwrap();
    let engine = Recorded { now, nexts };
    let mut terminal = Terminal::new(engine, system, cell);
    let mut now = Duration::ZERO;
    let mut before = json!(null);
    for step in list(&story["steps"]) {
        now += Duration::from_millis(1);
        let mouse = |at: &Value| Mouse {
            x: pair(at).0,
            y: pair(at).1,
            modifiers: Modifiers {
                shift: flag(&step["shift"]),
                alt: flag(&step["alt"]),
                control: flag(&step["control"]),
                meta: false,
            },
        };
        let button = match step["button"].as_u64() {
            None => None,
            Some(0) => Some(Button::Left),
            Some(1) => Some(Button::Middle),
            Some(_) => Some(Button::Right),
        };
        let output = step.get("output");
        let sent = if let Some(size) = step.get("resize") {
            terminal.resize(size_of(size), now);
            None
        } else if let Some(text) = step["write"].as_str() {
            terminal.write(text.as_bytes(), now);
            None
        } else if let Some(at) = step.get("press") {
            let clicks = step["clicks"].as_u64().unwrap() as usize;
            // The scrollbar is far to the right.
            terminal.press_mouse(button.unwrap(), mouse(at), clicks, 1000., now)
        } else if let Some(at) = step.get("move") {
            terminal.move_mouse(button, mouse(at), flag(&step["over"]), now)
        } else if let Some(at) = step.get("release") {
            terminal.release_mouse(button.unwrap(), mouse(at), now)
        } else if let Some(at) = step.get("wheel") {
            let down = step["down"].as_f64().unwrap();
            let up = -down / 120.;
            terminal.turn_wheel(Turn { up, down }, mouse(at), now)
        } else {
            now += DRAG_INTERVAL;
            terminal.tick(now);
            None
        };
        if let Some(output) = output {
            terminal.set_cell(pair(&output["cell"]));
        }
        let slider = terminal
            .slider(now)
            .map(|(slider, _)| [slider.top, slider.height]);
        let ours = json!({
            "first": terminal.screen().above,
            "selected": terminal.selected_text(),
            "sent": sent.unwrap_or_default(),
            "place": terminal.scroll().place(),
            "slider": slider,
        });
        let theirs = &step["then"];
        let same_slider = match (slider, theirs["slider"].is_null()) {
            (None, none) => none,
            (Some([top, height]), _) => pair(&theirs["slider"]) == (top, height),
        };
        let place = theirs["place"].as_f64().unwrap() - terminal.scroll().place();
        let same_slider = same_slider && place.abs() < 0.001;
        let same = ["first", "selected", "sent"]
            .iter()
            .all(|key| ours[key] == theirs[key]);
        if !(same && same_slider) {
            let mut step = step.clone();
            step["then"].take();
            return Err(format!(
                "{step}\n  before {before}\n  theirs {theirs}\n  ours   {ours}"
            ));
        }
        before = ours;
    }
    Ok(())
}

/// Shows what xterm.js had on its screen, one output after the other.
struct Recorded {
    now: Played,
    /// The next one is the last.
    nexts: Vec<Played>,
}

#[derive(Clone)]
struct Played {
    size: Size,
    history: usize,
    forgotten: u64,
    rows: Vec<Row>,
    cursor: Cursor,
    modes: Modes,
}

impl Engine for Recorded {
    fn write(&mut self, _: &[u8]) {
        self.now = self.nexts.pop().unwrap();
    }

    fn resize(&mut self, size: Size) {
        self.write(&[]);
        assert_eq!(self.size(), size);
    }

    fn size(&self) -> Size {
        self.now.size
    }

    fn history(&self) -> usize {
        self.now.history
    }

    fn forgotten(&self) -> u64 {
        self.now.forgotten
    }

    fn row(&self, row: usize) -> Option<Row> {
        self.now.rows.get(row).cloned()
    }

    fn cursor(&self) -> Cursor {
        self.now.cursor
    }

    fn modes(&self) -> Modes {
        self.now.modes
    }
}

impl Played {
    fn read(output: &Value) -> Self {
        let (column, row) = pair(&output["cursor"]);
        Self {
            size: size_of(&output["size"]),
            history: output["history"].as_u64().unwrap() as usize,
            forgotten: output["forgotten"].as_u64().unwrap(),
            rows: list(&output["rows"]).iter().map(read_row).collect(),
            cursor: Cursor {
                row: row as usize,
                column: column as usize,
                shape: None,
                blinks: None,
            },
            modes: Modes {
                application_cursor: flag(&output["applicationCursor"]),
                tracking: match output["tracking"].as_str().unwrap() {
                    "none" => Tracking::Off,
                    "x10" => Tracking::Presses,
                    "vt200" => Tracking::Buttons,
                    "drag" => Tracking::Drags,
                    "any" => Tracking::Moves,
                    other => panic!("{other}"),
                },
                encoding: match output["encoding"].as_str().unwrap() {
                    "DEFAULT" => Encoding::Bytes,
                    "SGR" => Encoding::Sgr,
                    "SGR_PIXELS" => Encoding::SgrPixels,
                    other => panic!("{other}"),
                },
                full_screen: flag(&output["fullScreen"]),
                ..Modes::default()
            },
        }
    }
}

fn read_row(row: &Value) -> Row {
    let continues = row.get("continues");
    let cells = list(continues.unwrap_or(row)).iter().map(|cell| {
        let (text, width) = match cell {
            Value::String(text) => (text.as_str(), Width::Narrow),
            Value::Array(wide) => (wide[0].as_str().unwrap(), Width::Wide),
            _ => ("", Width::Rest),
        };
        Cell {
            text: Text::from(text),
            width,
            ..Cell::default()
        }
    });
    Row {
        cells: cells.collect(),
        continues: continues.is_some(),
    }
}

fn size_of(size: &Value) -> Size {
    let (columns, rows) = pair(size);
    Size::new(rows as u32, columns as u32).unwrap()
}

fn pair(values: &Value) -> (f64, f64) {
    (values[0].as_f64().unwrap(), values[1].as_f64().unwrap())
}

fn list(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn flag(value: &Value) -> bool {
    value.as_bool().unwrap_or(false)
}
