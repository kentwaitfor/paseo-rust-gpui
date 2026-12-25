//! The Markdown samples, set as the original shows them.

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

/// With the fonts that `compare/original-chat.ts` gives to the original.
pub fn choices() -> Choices {
    let (ui, mono) = if cfg!(target_os = "macos") {
        (".SystemUIFont", "Menlo")
    } else {
        ("Liberation Sans", "Liberation Mono")
    };
    Choices {
        ui: ui.into(),
        mono: mono.into(),
        syntax: paseo_highlight::Theme::One,
    }
}

pub fn markdown(source: &str, density: Density) -> Markdown {
    let options = Options {
        workspace: Some(WORKSPACE),
        ..Options::default()
    };
    Markdown::new(source, options, choices(), density)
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
