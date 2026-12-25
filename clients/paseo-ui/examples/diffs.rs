//! Draws the changed files in `tests/diffs` as `compare/diff-pictures.ts` shows them in the original, without opening a
//! window.
//!
//!   cargo run -p paseo-ui --features driver --example diffs -- <folder> [part of a name]

use std::path::PathBuf;
use std::{env, fs};

use gpui::{point, px, size};
use paseo_content::diff::Arrangement;
use paseo_ui::content::Diffs;
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::theme::{Preference, ThemeName};
use serde_json::Value;

#[path = "../tests/diffs/mod.rs"]
mod diffs;
#[allow(dead_code, reason = "this one shows no Markdown")]
mod samples;

fn step(value: &Value) -> Step {
    let number = |at: usize| value[at].as_f64().expect("a number") as f32;
    let place = |at| point(px(number(at)), px(number(at + 1)));
    match value[0].as_str().expect("a kind") {
        "move" => Step::MoveTo(place(1)),
        "drag" => Step::Drag(place(1), place(3)),
        "click" => Step::Click(place(1), number(3) as usize),
        "scroll" => Step::Scroll(place(1), place(3)),
        kind => panic!("nobody knows how to {kind}"),
    }
}

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let only = arguments.next().unwrap_or_default();
    let samples: Value =
        serde_json::from_str(include_str!("../tests/diffs/samples.json")).expect("samples");
    for (name, shown) in samples["shown"].as_object().expect("pages by name") {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let name = format!("{name}-{theme:?}").to_lowercase();
            let file = folder.join(&name);
            let Ok(original) = fs::read_to_string(file.with_extension("json")) else {
                continue;
            };
            if !name.contains(&only) {
                continue;
            }
            let original: Value = serde_json::from_str(&original).expect("its size");
            let room = |side: &str| px(original[side].as_f64().expect("a length") as f32);
            let steps = shown["steps"].as_array().into_iter().flatten().map(step);
            let steps: Vec<_> = [Step::MoveTo(point(px(300.), px(300.)))]
                .into_iter()
                .chain(steps)
                .collect();
            let area = size(room("width"), room("height"));
            let png = folder.join(format!("{name}-port.png"));
            picture_after(&steps, &png, area, Preference::Always(theme), |_, cx| {
                let mut page = Diffs::new(diffs::files(), samples::choices(), cx);
                if shown["layout"] == "split" {
                    page.set_arrangement(Arrangement::Split, cx);
                }
                page.set_wraps(shown["wraps"] == true, cx);
                page
            });
            let places = serde_json::json!({ "height": original["height"], "lines": [] });
            fs::write(folder.join(format!("{name}-port.json")), places.to_string())
                .expect("a place for the size");
        }
    }
}
