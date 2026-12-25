//! Icons that show in color what kind of file something is.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{App, Global, Pixels, RenderImage, Window, div, img};

use crate::color::Color;

/// How much of its color an icon keeps. They are made to be the only colored thing in a row, and
/// here they are not.
const CHROMA: f64 = 0.65;

/// The icon of a file with this name.
#[derive(IntoElement)]
pub struct FileIcon {
    drawing: &'static str,
    size: Pixels,
}

impl FileIcon {
    pub fn new(name: &str, size: Pixels) -> Self {
        Self {
            drawing: drawing(name),
            size,
        }
    }
}

/// By the drawing, and by its size in pixels of the screen.
#[derive(Default)]
struct Drawn(HashMap<(&'static str, u32), Arc<RenderImage>>);

impl Global for Drawn {}

impl RenderOnce for FileIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { drawing, size } = self;
        let pixels = size.scale(window.scale_factor());
        let key = (drawing, pixels.as_f32().to_bits());
        let icons = cx.svg_renderer();
        let drawn = &mut cx.default_global::<Drawn>().0;
        if !drawn.contains_key(&key)
            // It is drawn at twice the size that it asks for.
            && let Ok(icon) = icons.render_single_frame(toned(drawing, pixels.as_f32() / 2.).as_bytes(), 1.)
        {
            drawn.insert(key, icon);
        }
        let icon = drawn.get(&key).cloned();
        div()
            .size(size)
            .flex_none()
            .children(icon.map(|icon| img(icon).size(size)))
    }
}

/// With quieter colors, and as a picture of this size.
fn toned(drawing: &str, size: f32) -> String {
    let mut parts = drawing.split('#');
    let mut toned = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let end = part
            .find(|letter: char| !letter.is_ascii_hexdigit())
            .unwrap_or(part.len());
        let (color, rest) = part.split_at(end);
        match parsed(color) {
            Some(color) => toned += &color.muted(CHROMA).to_string(),
            // The name of a shape.
            None => toned = format!("{toned}#{color}"),
        }
        toned += rest;
    }
    toned.replacen(
        "<svg ",
        &format!(r#"<svg width="{size}" height="{size}" "#),
        1,
    )
}

fn parsed(color: &str) -> Option<Color> {
    let long = match color.len() {
        3 => color.chars().flat_map(|digit| [digit; 2]).collect(),
        6 => color.to_owned(),
        _ => return None,
    };
    u32::from_str_radix(&long, 16).ok().map(Color::hex)
}

fn drawing(name: &str) -> &'static str {
    macro_rules! icon {
        ($name:literal) => {
            include_str!(concat!("../assets/file-icons/", $name, ".svg"))
        };
    }
    let end = name.rsplit_once('.').map(|(_, end)| end.to_lowercase());
    match end.as_deref().unwrap_or_default() {
        "astro" => icon!("astro"),
        "c" => icon!("c"),
        "clj" => icon!("clojure"),
        "bash" | "sh" => icon!("console"),
        "cpp" => icon!("cpp"),
        "cs" => icon!("csharp"),
        "css" => icon!("css"),
        "dart" => icon!("dart"),
        "sql" => icon!("database"),
        "txt" => icon!("document"),
        "ex" | "exs" => icon!("elixir"),
        "erl" => icon!("erlang"),
        "go" => icon!("go"),
        "gradle" => icon!("gradle"),
        "gql" | "graphql" => icon!("graphql"),
        "groovy" => icon!("groovy"),
        "h" => icon!("h"),
        "hs" => icon!("haskell"),
        "hcl" => icon!("hcl"),
        "hpp" => icon!("hpp"),
        "html" => icon!("html"),
        "gif" | "ico" | "jpeg" | "jpg" | "png" | "webp" => icon!("image"),
        "java" => icon!("java"),
        "js" => icon!("javascript"),
        "json" => icon!("json"),
        "kt" => icon!("kotlin"),
        "less" => icon!("less"),
        "lock" => icon!("lock"),
        "lua" => icon!("lua"),
        "markdown" | "md" => icon!("markdown"),
        "nix" => icon!("nix"),
        "ml" => icon!("ocaml"),
        "php" => icon!("php"),
        "py" => icon!("python"),
        "r" => icon!("r"),
        "jsx" => icon!("react"),
        "tsx" => icon!("react-ts"),
        "rb" => icon!("ruby"),
        "rs" => icon!("rust"),
        "scss" => icon!("sass"),
        "scala" => icon!("scala"),
        "cfg" | "conf" | "ini" => icon!("settings"),
        "svelte" => icon!("svelte"),
        "svg" => icon!("svg"),
        "swift" => icon!("swift"),
        "tf" => icon!("terraform"),
        "toml" => icon!("toml"),
        "ts" => icon!("typescript"),
        "vue" => icon!("vue"),
        "wasm" => icon!("webassembly"),
        "xml" => icon!("xml"),
        "yaml" | "yml" => icon!("yaml"),
        "zig" => icon!("zig"),
        _ => icon!("file"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_name_decides() {
        let icon = |name| drawing(name);
        assert_eq!(icon("main.RS"), icon("a.b.rs"));
        assert_ne!(icon("main.rs"), icon("rs"));
        assert_eq!(icon("Makefile"), icon("name."));
        assert_eq!(icon("pic.png"), icon("pic.webp"));
    }

    /// The expected colors are what the original makes of them.
    #[test]
    fn colors_get_quieter() {
        assert_eq!(
            toned(r##"<svg a="#ff5252" b="#fff" c="url(#a)"/>"##, 16.),
            r##"<svg width="16" height="16" a="#df736d" b="#ffffff" c="url(#a)"/>"##
        );
    }
}
