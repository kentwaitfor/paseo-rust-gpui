//! Draws the Markdown samples as `compare/markdown-pictures.ts` shows them in the original, without
//! opening a window, and saves where each piece of text is.
//!
//!   cargo run -p paseo-ui --features driver --example markdown -- <folder> [sample]

use std::path::{Path, PathBuf};
use std::{env, fs};

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, px, size};
use paseo_content::markdown::prepare::Options;
use paseo_ui::content::{Choices, Density, Markdown};
use paseo_ui::driver::picture;
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};

struct Sheet {
    markdown: Entity<Markdown>,
}

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .child(self.markdown.clone())
    }
}

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let only = arguments.next();
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/markdown");
    fs::create_dir_all(&folder).expect("a folder to write to");
    for sample in fs::read_dir(samples).expect("the samples") {
        let sample = sample.expect("a sample").path();
        let name = sample
            .file_stem()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        if only.as_ref().is_some_and(|only| *only != name) {
            continue;
        }
        let source = fs::read_to_string(&sample).expect("a text");
        for (wide, width) in [("wide", 804.), ("phone", 358.)] {
            for theme in [ThemeName::Light, ThemeName::Dark] {
                let file = folder.join(format!("{name}-{wide}-{theme:?}").to_lowercase());
                let original = file.with_extension("json");
                let height = fs::read_to_string(&original).ok().and_then(|original| {
                    let original: serde_json::Value = serde_json::from_str(&original).ok()?;
                    original["height"].as_f64()
                });
                let area = size(px(width), px(height.unwrap_or(1000.) as f32));
                let density = Density {
                    is_narrow: wide == "phone",
                    ..Density::default()
                };
                let choices = Choices {
                    ui: "Liberation Sans".into(),
                    mono: "Liberation Mono".into(),
                    syntax: paseo_highlight::Theme::One,
                };
                let png = PathBuf::from(format!("{}-port.png", file.display()));
                picture(&png, area, Preference::Always(theme), |window, cx| {
                    let markdown = Markdown::new(
                        &source,
                        Options {
                            workspace: Some("/w"),
                            ..Options::default()
                        },
                        choices,
                        density,
                    );
                    let (height, places) = markdown.places(width, window, cx);
                    let places = serde_json::json!({ "height": height, "lines": places });
                    let json = PathBuf::from(format!("{}-port.json", file.display()));
                    fs::write(json, places.to_string()).expect("a place for the positions");
                    Sheet {
                        markdown: cx.new(|_| markdown),
                    }
                });
            }
        }
    }
}
