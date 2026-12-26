//! Icons whose SVG somebody sent, such as a daemon for the sources of its usage.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{App, Global, Pixels, RenderImage, SharedString, Window, div, img};

use crate::color::Color;
use crate::icon::drawing;

/// Draws the text of an SVG. `color` is what it calls `currentColor`. It keeps its other colors.
pub fn given_icon(text: impl Into<SharedString>, size: Pixels, color: Color) -> GivenIcon {
    GivenIcon {
        text: text.into(),
        size,
        color,
    }
}

#[derive(IntoElement)]
pub struct GivenIcon {
    text: SharedString,
    size: Pixels,
    color: Color,
}

/// What the icons with colors of their own look like, by their final text. `None` if one can't be
/// read.
#[derive(Default)]
struct Drawn(HashMap<String, Option<Arc<RenderImage>>>);

impl Global for Drawn {}

impl Drawn {
    /// More than this are only there after many changes of the theme or of the zoom.
    const MOST: usize = 128;
}

impl RenderOnce for GivenIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { text, size, color } = self;
        let place = div().size(size).flex_none();
        if !has_own_colors(&text) {
            return place.child(drawing(&text, size).text_color(color));
        }
        let pixels = size.scale(window.scale_factor()).as_f32();
        // It is drawn at twice the size that it asks for.
        let text = sized(
            &text.replace("currentColor", &color.to_string()),
            pixels / 2.,
        );
        let icons = cx.svg_renderer();
        let drawn = &mut cx.default_global::<Drawn>().0;
        if drawn.len() >= Drawn::MOST && !drawn.contains_key(&text) {
            drawn.clear();
        }
        let icon = drawn.entry(text);
        let icon = icon.or_insert_with_key(|text| {
            let icon = icons.render_single_frame(text.as_bytes(), 1.);
            icon.ok()
        });
        place.children(icon.clone().map(|icon| img(icon).size(size)))
    }
}

/// Whether one color for all of it is not enough. Without any color it is black, as in a browser.
fn has_own_colors(text: &str) -> bool {
    let mut has_current = false;
    for color in colors(text) {
        match color {
            "none" | "transparent" | "inherit" => {}
            "currentColor" | "currentcolor" => has_current = true,
            _ => return true,
        }
    }
    !has_current
}

/// The values of all attributes and styles that color something.
fn colors(text: &str) -> impl Iterator<Item = &str> {
    let names = ["fill", "stroke", "stop-color"];
    names.into_iter().flat_map(move |name| {
        text.match_indices(name).filter_map(move |(at, _)| {
            // Not the end of another name.
            let before = text[..at].chars().next_back()?;
            if before.is_alphanumeric() || before == '-' {
                return None;
            }
            let rest = text[at + name.len()..].trim_start();
            if let Some(value) = rest.strip_prefix('=') {
                let value = value.trim_start();
                let quote = value
                    .chars()
                    .next()
                    .filter(|quote| matches!(quote, '"' | '\''))?;
                let value = &value[1..];
                return Some(value[..value.find(quote)?].trim());
            }
            let value = rest.strip_prefix(':')?;
            let end = value.find([';', '"', '\'', '}', '<']);
            Some(value[..end.unwrap_or(value.len())].trim())
        })
    })
}

/// With another size than its own.
fn sized(text: &str, size: f32) -> String {
    let Some(start) = text.find("<svg") else {
        return text.into();
    };
    let Some(end) = text[start..].find('>').map(|end| start + end) else {
        return text.into();
    };
    let mut root = text[start + 4..end].to_owned();
    for name in [" width=", " height="] {
        let Some(at) = root.find(name) else { continue };
        let value = at + name.len();
        let quote = root[value..].chars().next();
        let close = quote.and_then(|quote| root[value + 1..].find(quote));
        if let Some(close) = close {
            root.replace_range(at..value + close + 2, "");
        }
    }
    let (before, after) = (&text[..start], &text[end..]);
    format!(r#"{before}<svg width="{size}" height="{size}"{root}{after}"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_color_is_enough_for_most() {
        for text in [
            r#"<svg fill="none" stroke="currentColor" stroke-width="2"/>"#,
            r#"<svg fill='currentColor'><path fill-rule="evenodd" fill-opacity="0.5"/></svg>"#,
            r#"<svg style="fill: currentColor; stroke:none"/>"#,
        ] {
            assert!(!has_own_colors(text), "{text}");
        }
        for text in [
            r##"<svg fill="currentColor"><path fill="#f00"/></svg>"##,
            r#"<svg fill="none"><path stroke="url(#a)"/></svg>"#,
            r#"<svg fill="currentColor"><style>.a{fill:red}</style></svg>"#,
            // It is black.
            "<svg><path/></svg>",
        ] {
            assert!(has_own_colors(text), "{text}");
        }
    }

    #[test]
    fn it_gets_the_size_that_is_wanted() {
        assert_eq!(
            sized(
                r#"<?xml?><svg width="1em" stroke-width="2" height='9'><rect width="4"/></svg>"#,
                8.
            ),
            r#"<?xml?><svg width="8" height="8" stroke-width="2"><rect width="4"/></svg>"#
        );
        assert_eq!(sized("no drawing", 8.), "no drawing");
    }
}
