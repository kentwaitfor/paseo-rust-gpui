//! A trial: draws a Mermaid diagram as SVG, with the look of the Mermaid version in Paseo.

use merman::svg::{LineTextMeasurer, LineTextMetrics, SvgPipeline, TextStyle};
use merman::{MermaidConfig, Renderer};
use serde_json::{Value, json};

/// How wide a text is, by its size and whether it is bold.
pub type Width = fn(&str, f64, bool) -> f64;

/// The diagram as SVG, or why it cannot be drawn.
pub fn draw(source: &str, dark: bool, page_width: f64, width: Width) -> Result<String, String> {
    let tall = [
        "flowchart",
        "graph",
        "stateDiagram",
        "classDiagram",
        "erDiagram",
    ];
    let tall = tall
        .iter()
        .any(|kind| source.trim_start().starts_with(kind));
    let renderer = Renderer::builder()
        .parity_v12_defaults()
        .with_site_config(MermaidConfig::from_value(looks(dark, page_width)))
        .with_svg_pipeline(SvgPipeline::resvg_safe())
        .with_line_text_measurer(Lines { tall, width })
        .build()
        .map_err(|error| error.to_string())?;
    renderer
        .render_svg(source)
        .map(|drawn| drawn.svg().to_owned())
        .map_err(|error| error.to_string())
}

/// Mermaid 11 has no least width for a box, wraps later, and uses its classic look.
fn looks(dark: bool, page_width: f64) -> Value {
    let theme = if dark { "dark" } else { "default" };
    let plain =
        json!({ "look": "classic", "theme": theme, "layout": "dagre", "htmlLabels": false });
    let boxes = json!({
        "look": "classic", "theme": theme, "layout": "dagre", "htmlLabels": false,
        "minNodeWidth": 0, "wrappingWidth": 200,
    });
    json!({
        "theme": theme, "look": "classic", "layout": "dagre", "htmlLabels": false, "securityLevel": "strict",
        "flowchart": boxes, "state": boxes, "class": plain, "er": plain,
        "mindmap": { "look": "classic", "theme": theme, "layout": "cose-bilkent", "layoutAlgorithm": "cose-bilkent" },
        "gantt": { "useWidth": page_width },
    })
}

struct Lines {
    tall: bool,
    width: Width,
}

impl LineTextMeasurer for Lines {
    fn measure_line(&self, text: &str, style: &TextStyle) -> Option<LineTextMetrics> {
        let weight = style.font_weight.as_deref();
        let bold = weight.is_some_and(|w| w == "bold" || w.parse::<u32>().is_ok_and(|w| w >= 600));
        let size = style.font_size;
        let (up, down) = if self.tall {
            (1.2 * size, 0.3 * size)
        } else {
            ((0.905 * size).round(), (0.212 * size).round())
        };
        Some(LineTextMetrics::new(
            (self.width)(text, size, bold),
            up,
            down,
        ))
    }
}
