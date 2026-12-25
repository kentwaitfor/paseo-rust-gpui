//! Draws the tool calls in `tests/calls.json` as `compare/code-pictures.ts` shows them in the original, without
//! opening a window, also with something selected, and saves where each piece of text is.
//!
//!   cargo run -p paseo-ui --features driver --example code -- <folder> [call]

use std::path::PathBuf;
use std::{env, fs};

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, point, px, size};
use paseo_content::changes;
use paseo_ui::content::{Listing, Place, Rows, Selection, selectable};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};
use serde_json::Value;

#[allow(dead_code, reason = "this one shows no Markdown")]
mod samples;

const WIDTH: f32 = 760.;
/// From where to where the mouse selects something for a second picture.
const SELECTED: [(f32, f32); 2] = [(60., 9.), (150., 80.)];

struct Page {
    selection: Entity<Selection>,
    listing: Entity<Listing>,
    is_change: bool,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(if self.is_change {
                cx.theme().colors.surface1
            } else {
                cx.theme().colors.surface2
            })
            .child(selectable(&self.selection, self.listing.clone(), cx))
    }
}

fn rows(call: &Value) -> Rows {
    let text = |name: &str| call[name].as_str();
    let path = text("filePath").expect("a path");
    match text("type").expect("a type") {
        "edit" => {
            let lines = match text("unifiedDiff") {
                Some(change) => changes::parse(change),
                None => changes::compare(
                    text("oldString").unwrap_or(""),
                    text("newString").unwrap_or(""),
                ),
            };
            Rows::change(&lines, path)
        }
        kind => {
            let first = (kind == "read").then(|| call["offset"].as_i64().unwrap_or(1));
            Rows::file(text("content").expect("a text"), path, first)
        }
    }
}

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let only = arguments.next();
    fs::create_dir_all(&folder).expect("a folder to write to");
    let calls = include_str!("../tests/calls.json");
    let calls: Value = serde_json::from_str(calls).expect("the calls");
    for (name, call) in calls.as_object().expect("calls by name") {
        if only.as_ref().is_some_and(|only| only != name) {
            continue;
        }
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("{name}-{theme:?}").to_lowercase());
            let original = fs::read_to_string(file.with_extension("json")).ok();
            let original = original.and_then(|text| serde_json::from_str::<Value>(&text).ok());
            let room = |side: &str| {
                let room = original
                    .as_ref()
                    .and_then(|original| original[side].as_f64());
                room.map_or(WIDTH, |room| room as f32)
            };
            let area = size(px(room("width").min(WIDTH)), px(room("height")));
            let [from, to] = SELECTED.map(|(x, y)| point(px(x), px(y)));
            for (end, steps) in [("", vec![]), ("-selected", vec![Step::Drag(from, to)])] {
                let file = format!("{}{end}", file.display());
                let png = PathBuf::from(format!("{file}-port.png"));
                let view = |window: &mut Window, cx: &mut Context<Page>| {
                    let selection = cx.new(Selection::new);
                    let listing = cx.new(|cx| {
                        let listing = Listing::new(rows(call), samples::choices());
                        listing.selected_in(&selection, Place::default(), cx)
                    });
                    let ([width, height], places) =
                        listing.update(cx, |listing, cx| listing.places(window, cx));
                    let places =
                        serde_json::json!({ "width": width, "height": height, "lines": places });
                    fs::write(format!("{file}-port.json"), places.to_string())
                        .expect("a place for the positions");
                    Page {
                        selection,
                        listing,
                        is_change: call["type"] == "edit",
                    }
                };
                picture_after(&steps, &png, area, Preference::Always(theme), view);
            }
        }
    }
}
