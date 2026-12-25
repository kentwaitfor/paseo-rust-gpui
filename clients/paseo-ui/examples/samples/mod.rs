//! The Markdown samples, set as the original shows them on Linux.

use std::fs;
use std::path::{Path, PathBuf};

use gpui::Context;
use paseo_content::links::{PicturePlace, picture_place};
use paseo_content::markdown::prepare::Options;
use paseo_ui::content::{Choices, Density, Markdown, Picture};

/// Nothing is there. It is only what the texts call the folder with the pictures.
const WORKSPACE: &str = "/w";

pub fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/markdown")
}

pub fn markdown(source: &str, density: Density) -> Markdown {
    let choices = Choices {
        ui: "Liberation Sans".into(),
        mono: "Liberation Mono".into(),
        syntax: paseo_highlight::Theme::One,
    };
    let options = Options {
        workspace: Some(WORKSPACE),
        ..Options::default()
    };
    Markdown::new(source, options, choices, density)
}

/// Gets the pictures that a text shows.
pub fn show_pictures(markdown: &mut Markdown, cx: &mut Context<Markdown>) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures");
    for source in markdown.missing_pictures() {
        let bytes = match picture_place(&source, None, Some(WORKSPACE)) {
            Some(PicturePlace::File { path, .. }) => fs::read(folder.join(path)).ok(),
            Some(PicturePlace::Address(_)) | None => None,
        };
        let picture = bytes.map_or(Picture::Unavailable, |bytes| {
            Picture::read(bytes, &cx.svg_renderer())
        });
        markdown.set_picture(&source, picture, cx);
    }
}
