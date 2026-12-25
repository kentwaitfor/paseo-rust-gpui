//! The light that goes over the label of what runs.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ContentMask, Context, Pixels, SharedString, Task, TextAlign, TextRun, Window,
    canvas, point, px, size,
};
use paseo_ui::color::Color;

/// Everything that shows that somebody works moves on this grid.
const STEPS_PER_SECOND: f32 = 30.;
/// How finely the soft edges of the light are drawn.
const STRIP: Pixels = px(2.);
/// How bright it is at which part of its width.
const EDGES: [(f32, f32); 6] = [
    (0., 0.),
    (0.24, 0.45),
    (0.4, 1.),
    (0.6, 1.),
    (0.76, 0.45),
    (1., 0.),
];

/// The texts of a row, over which the light goes from left to right.
#[derive(IntoElement)]
pub(crate) struct Shimmer {
    pub(crate) label: SharedString,
    pub(crate) about: Option<SharedString>,
    /// Between both.
    pub(crate) gap: Pixels,
    pub(crate) size: Pixels,
    pub(crate) line: Pixels,
}

/// Longer labels take longer.
fn steps(label: &str, about: Option<&str>) -> u32 {
    let units = |text: &str| text.trim().encode_utf16().count();
    let chars = units(label) + about.map_or(0, units);
    let less = if chars <= 12 { 0.25 } else { 0. };
    let seconds = (1.25 + chars as f32 * 0.008 - less).clamp(1., 2.3);
    (seconds * STEPS_PER_SECOND).round() as u32
}

fn brightness(part: f32) -> f32 {
    let pairs = EDGES.iter().zip(&EDGES[1..]);
    let mut around = pairs.filter(|((from, _), (to, _))| (*from..=*to).contains(&part));
    around.next().map_or(0., |((from, low), (to, high))| {
        low + (high - low) * (part - from) / (to - from)
    })
}

struct Beat {
    step: u32,
    _next: Task<()>,
}

impl Beat {
    fn new(step: u32, cx: &Context<Self>) -> Self {
        let rest = Duration::from_secs_f32(1. / STEPS_PER_SECOND);
        let wait = cx.background_executor().timer(rest);
        let next = cx.spawn(async move |beat, cx| {
            wait.await;
            let _ = beat.update(cx, |beat, cx| {
                *beat = Self::new(step.wrapping_add(1), cx);
                cx.notify();
            });
        });
        Self { step, _next: next }
    }
}

impl RenderOnce for Shimmer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let steps = steps(&self.label, self.about.as_deref());
        // The light is before the text then.
        let step = if cx.reduce_motion() {
            0
        } else {
            let beat = window.use_keyed_state("shimmer-beat", cx, |_, cx| Beat::new(0, cx));
            beat.read(cx).step % steps
        };
        let part = step as f32 / steps as f32;
        canvas(
            |_, _, _| (),
            move |row, (), window, cx| self.paint(row, part, window, cx),
        )
        .absolute()
        .inset_0()
    }
}

impl Shimmer {
    fn paint(self, row: Bounds<Pixels>, part: f32, window: &mut Window, cx: &mut App) {
        let run = window.text_style().to_run(0);
        let texts = window.text_system().clone();
        let run = |len, color: Color| TextRun {
            len,
            color: color.into(),
            ..run.clone()
        };
        let mut left = row.left();
        let mut end = left;
        let mut spans = vec![];
        for text in [Some(self.label), self.about].into_iter().flatten() {
            let runs = [run(text.len(), Color::WHITE)];
            let width = texts
                .shape_line(text.clone(), self.size, &runs, None)
                .width();
            end = (left + width).min(row.right());
            spans.push((text, left));
            left += width + self.gap;
        }
        let band = ((end - row.left()) * 0.22).clamp(px(42.), px(120.));
        let from = row.left() - band;
        let at = from + (end - from) * part;
        let top = row.top() + (row.size.height - self.line) / 2.;
        let count = (band / STRIP).ceil() as usize;
        for strip in 0..count {
            let x = at + STRIP * strip as f32;
            let light = brightness((STRIP * (strip as f32 + 0.5) / band).min(1.));
            let strip = Bounds::new(point(x, row.top()), size(STRIP, row.size.height));
            let bounds = strip.intersect(&row);
            if bounds.size.width <= px(0.) {
                continue;
            }
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for (text, left) in &spans {
                    let runs = [run(text.len(), Color::WHITE.alpha(light))];
                    let line = texts.shape_line(text.clone(), self.size, &runs, None);
                    // Without it, only the light is missing.
                    let _ = line.paint(
                        point(*left, top),
                        self.line,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longer_label_takes_longer() {
        assert_eq!(steps("Read", None), 31);
        assert_eq!(steps("Read", Some("src/main.rs")), 41);
        assert_eq!(steps(&"a".repeat(500), None), 69);
    }

    #[test]
    fn its_edges_are_soft() {
        for (part, light) in [(0., 0.), (0.12, 0.225), (0.5, 1.), (0.76, 0.45), (1., 0.)] {
            assert!((brightness(part) - light).abs() < 0.001, "at {part}");
        }
    }
}
