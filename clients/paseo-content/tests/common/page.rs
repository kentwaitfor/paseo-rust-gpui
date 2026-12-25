//! Uses a page of changes as `compare/page-original.mjs` does Paseo's.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use paseo_content::changes::Kind;
use paseo_content::diff::{
    Arrangement, Body, Cell, Change, Document, File, Hit, Hunk, Line, Position, Ruler, Section,
    Selection, Setting, Span, Stretch,
};
use serde_json::{Value, json};

use super::Places;

/// A made-up font that joins some letters.
struct Font;

impl Ruler for Font {
    fn width(&self, text: &str) -> f64 {
        let is_arabic = |c: char| ('\u{600}'..'\u{700}').contains(&c);
        let mut width = 0.;
        let mut before = None;
        for c in text.chars() {
            width += match c {
                '\0'..'\u{300}' => 7.25,
                c if is_arabic(c) => {
                    if before.is_some_and(is_arabic) {
                        4.
                    } else {
                        6.
                    }
                }
                '\u{300}'..'\u{370}' | '\u{200d}' => 0.,
                _ => 13.5,
            };
            if before.is_some_and(|before| "=->:+".contains(before)) && "=>:+-".contains(c) {
                width -= 0.5;
            }
            before = Some(c);
        }
        width
    }
}

struct Person {
    all: Vec<Arc<File>>,
    files: Vec<Arc<File>>,
    collapsed: HashSet<String>,
    setting: Setting,
    view: f64,
    scroll: f64,
    document: Option<Document>,
    selection: Option<Selection>,
}

pub fn run(case: &Value) -> Value {
    let number = |name: &str| case[name].as_f64().expect("a number");
    let all: Vec<_> = list(&case["files"])
        .map(|value| Arc::new(file(value)))
        .collect();
    let mut person = Person {
        files: all.clone(),
        all,
        collapsed: HashSet::new(),
        setting: Setting {
            arrangement: if case["split"] == true {
                Arrangement::Split
            } else {
                Arrangement::Unified
            },
            wraps: case["wraps"] == true,
            width: number("width"),
            size: number("size"),
            line_height: (number("size") * 1.5).round(),
        },
        view: number("view"),
        scroll: 0.,
        document: None,
        selection: None,
    };
    person.settle();
    let mut results = vec![person.shown()];
    for action in list(&case["actions"]) {
        let result = person.act(action);
        person.settle();
        results.push(json!([result, person.shown()]));
    }
    json!(results.into_iter().map(whole).collect::<Vec<_>>())
}

/// Writes whole numbers as JavaScript does.
fn whole(value: Value) -> Value {
    match value {
        Value::Array(values) => values.into_iter().map(whole).collect(),
        Value::Number(number) => match number.as_f64() {
            Some(float) if float.fract() == 0. => json!(float as i64),
            _ => Value::Number(number),
        },
        value => value,
    }
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().expect("a list").iter()
}

fn file(value: &Value) -> File {
    let hunk = |value: &Value| {
        let number = |at: usize| value[at].as_u64().expect("a number");
        let span = |at| Span {
            start: number(at),
            count: number(at + 1),
        };
        let line = |value: &Value| Line {
            kind: match value[0].as_str() {
                Some("add") => Kind::Added,
                Some("remove") => Kind::Removed,
                Some("context") => Kind::Context,
                _ => Kind::Header,
            },
            text: value[1].as_str().expect("a text").to_owned(),
            pieces: Vec::new(),
        };
        Hunk {
            old: span(0),
            new: span(2),
            lines: list(&value[4]).map(line).collect(),
        }
    };
    File {
        path: value[0].as_str().expect("a path").to_owned(),
        old_path: None,
        change: Change::Modified,
        additions: 0,
        deletions: 0,
        body: match value[1].as_str() {
            Some("binary") => Body::Binary,
            Some(_) => Body::TooLarge,
            None => Body::Hunks(list(&value[1]).map(hunk).collect()),
        },
    }
}

impl Person {
    fn document(&self) -> &Document {
        self.document.as_ref().expect("it was settled")
    }

    fn settle(&mut self) {
        let held = self
            .document
            .as_ref()
            .map(|document| document.hold(self.scroll));
        let before = self.document.take();
        let mut document = Document::new(&self.files, &self.collapsed, self.setting, &Font, before);
        document.settle_at(&mut self.scroll, self.view, held, &Font);
        self.document = Some(document);
    }

    fn place(&self, value: &Value) -> (f64, f64) {
        let number = |at: usize| value[at].as_f64().expect("a number");
        (
            number(0) % self.setting.width,
            self.scroll + number(1) % self.view,
        )
    }

    fn hit(&self, (x, y): (f64, f64)) -> Option<Hit> {
        self.document().hit(x, y, self.scroll, 7.)
    }

    fn act(&mut self, action: &Value) -> Value {
        let file = || {
            let at = action[1].as_u64()? as usize;
            self.files.get(at.checked_rem(self.files.len())?).cloned()
        };
        match action[0].as_str().expect("an action") {
            "select" => return self.select(action),
            "all" => {
                let near = action[1].is_array().then(|| self.place(&action[1]));
                let near = near.and_then(|near| match self.hit(near)? {
                    Hit::Text { position, .. } => Some(position),
                    Hit::Header(_) => None,
                });
                self.selection = self.document().all(near);
                return Value::Null;
            }
            "scroll" => {
                let most = (self.document().height() - self.view).max(0.);
                self.scroll = (action[1].as_f64().expect("a number") * most).round();
                return Value::Null;
            }
            "wrap" => {
                self.setting.wraps = !self.setting.wraps;
                return Value::Null;
            }
            "width" => {
                self.setting.width = action[1].as_f64().expect("a number");
                return Value::Null;
            }
            "toggle" => {
                if let Some(file) = file()
                    && !self.collapsed.remove(&file.path)
                {
                    self.collapsed.insert(file.path.clone());
                }
            }
            "leave out" => {
                if let Some(file) = file() {
                    if self.files.len() < self.all.len() {
                        self.files.clone_from(&self.all);
                    } else {
                        self.files.retain(|other| !Arc::ptr_eq(other, &file));
                    }
                }
            }
            "arrange" => {
                self.setting.arrangement = match self.setting.arrangement {
                    Arrangement::Unified => Arrangement::Split,
                    Arrangement::Split => Arrangement::Unified,
                }
            }
            "size" => {
                self.setting.size = action[1].as_f64().expect("a number");
                self.setting.line_height = (self.setting.size * 1.5).round();
            }
            action => panic!("no such action: {action}"),
        }
        self.selection = None;
        Value::Null
    }

    fn select(&mut self, action: &Value) -> Value {
        let from = self.place(&action[2]);
        let near = action[4].as_f64().expect("a number");
        let to = if near < 40. {
            (from.0 + near, from.1 + near)
        } else {
            self.place(&action[3])
        };
        let hits = [from, to].map(|place| self.hit(place));
        let document = self.document();
        let [
            Some(Hit::Text {
                position: start,
                letter: first,
            }),
            Some(Hit::Text {
                position: end,
                letter: last,
            }),
        ] = hits
        else {
            let hits = hits.map(|hit| match hit {
                None => Value::Null,
                Some(Hit::Header(section)) => {
                    json!(document.sections()[section].file.path)
                }
                Some(Hit::Text { position, .. }) => self.position(position),
            });
            return json!(hits);
        };
        let both = |stretch: &dyn Fn(Position, usize) -> Option<Range<Position>>| {
            Some(Selection::between(
                stretch(start, first)?,
                stretch(end, last)?,
            ))
        };
        self.selection = match action[1].as_str() {
            Some("letter") => Some(Selection {
                anchor: start,
                head: end,
            }),
            Some("word") => both(&|position, letter| document.word(position, letter)),
            _ => both(&|position, _| document.line(position)),
        };
        json!("selected")
    }

    fn position(&self, position: Position) -> Value {
        let section = &self.document().sections()[position.section];
        let cells = section.rows[position.row].cells().expect("text");
        let text = cells
            .get(position.column)
            .expect("text")
            .text(&section.file);
        let at = Places::new(text).at(position.at);
        json!([position.section, position.row, position.column, at])
    }

    fn shown(&self) -> Value {
        let document = self.document();
        let selected = self.selection.map(|selection| {
            let marks = document.marks(&selection).map(|mark| {
                json!([
                    mark.section,
                    mark.x,
                    mark.y,
                    mark.width,
                    mark.room.0,
                    mark.room.1
                ])
            });
            json!([
                self.position(selection.anchor),
                self.position(selection.head),
                document.copied(&selection),
                marks.collect::<Vec<_>>(),
            ])
        });
        let pinned = document.section_at(self.scroll);
        let seen = Stretch {
            top: self.scroll,
            height: self.view,
        };
        let (mut before, mut rows) = (0, None::<[usize; 2]>);
        for (at, section) in document.sections().iter().enumerate() {
            let within = section.rows_in(seen);
            assert!(within.is_empty() || document.sections_in(seen).contains(&at));
            if !within.is_empty() {
                let start = rows.map_or(before + within.start, |rows| rows[0]);
                rows = Some([start, before + within.end]);
            }
            before += section.shown_rows().len();
        }
        let header = pinned.map(|at| (at, document.header_top(at, self.scroll) - self.scroll));
        let sections: Vec<_> = document.sections().iter().map(section).collect();
        json!([
            self.scroll,
            document.height(),
            header,
            rows,
            sections,
            selected
        ])
    }
}

fn section(section: &Section) -> Value {
    let cell = |cell: Option<&Cell>| {
        let cell = cell?;
        let text = cell.text(&section.file);
        let places = Places::new(text);
        let fragments = cell.fragments().iter().map(|fragment| {
            let letters = fragment.letters.iter();
            let letters = letters.map(|letter| json!([places.at(letter.start), letter.width]));
            json!([
                places.at(fragment.range.start),
                places.at(fragment.range.end),
                fragment.text,
                fragment.width,
                letters.collect::<Vec<_>>(),
            ])
        });
        let kind = match cell.kind {
            Kind::Added => "add",
            Kind::Removed => "remove",
            Kind::Context => "context",
            Kind::Header => "header",
        };
        Some(json!([
            kind,
            cell.number,
            text,
            fragments.collect::<Vec<_>>()
        ]))
    };
    let rows = section.shown_rows().iter().map(|row| {
        let cells = row.cells().map(|cells| {
            let columns = 0..cells.count();
            columns
                .map(|column| cell(cells.get(column)))
                .collect::<Vec<_>>()
        });
        json!([section.body() + row.top, row.height, cells])
    });
    json!([
        section.file.path,
        section.top,
        section.bottom(),
        section.gutter,
        section.overflow(),
        rows.collect::<Vec<_>>(),
    ])
}
