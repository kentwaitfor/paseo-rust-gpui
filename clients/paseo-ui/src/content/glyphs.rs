//! Puts letters on the window.

use gpui::{Hsla, LineLayout, Pixels, Point, Window, px};

/// `start` is where the letters stand. `color` gets the place of a letter in the text. Letters that nobody can see are
/// left out.
pub(crate) fn paint(
    line: &LineLayout,
    start: Point<Pixels>,
    color: impl Fn(usize) -> Hsla,
    window: &mut Window,
) {
    let scale = window.scale_factor();
    let baseline = px((f32::from(start.y) * scale).round() / scale);
    let seen = window.content_mask().bounds;
    // Letters may reach out of their room.
    let beside = line.font_size * 2.;
    for run in &line.runs {
        for glyph in &run.glyphs {
            let x = start.x + glyph.position.x;
            if x < seen.left() - beside || x > seen.right() + beside {
                continue;
            }
            let place = gpui::point(x, baseline + glyph.position.y);
            // One that can't be drawn is left out.
            let _ = if glyph.is_emoji {
                window.paint_emoji(place, run.font_id, glyph.id, line.font_size)
            } else {
                let color = color(glyph.index);
                window.paint_glyph(place, run.font_id, glyph.id, line.font_size, color)
            };
        }
    }
}
