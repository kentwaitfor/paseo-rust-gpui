//! Draws Mermaid diagrams as SVG with merman, and with the look of Mermaid 11, which Paseo has.

mod dates;
mod italics;
mod kind;
mod letters;

use merman::svg::SvgPipeline;
use merman::{MermaidConfig, Renderer};
use serde_json::{Value, json};

pub use self::letters::{Font, Letters, Reach};

use self::kind::Kind;
use self::letters::Measured;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub is_dark: bool,
    /// How wide the page is, in points. Some diagrams fill it.
    pub page_width: f64,
    /// Whether dates are left out that would be on top of others.
    pub thins_dates: bool,
}

/// Why something is no diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoDiagram(pub String);

/// The diagram as SVG. What draws it has to know how wide its own letters are.
pub fn draw(source: &str, look: Look, letters: impl Letters) -> Result<String, NoDiagram> {
    let fail = |why: String| NoDiagram(why);
    let kind = Kind::of(source);
    let measured = Measured::new(letters, kind);
    let renderer = Renderer::builder()
        .parity_v12_defaults()
        .with_site_config(MermaidConfig::from_value(settings(look)))
        .with_svg_pipeline(SvgPipeline::resvg_safe())
        .with_line_text_measurer(measured.clone())
        .build()
        .map_err(|error| fail(error.to_string()))?;
    let marked = italics::mark(source, kind);
    let drawn = renderer
        .render_svg(&marked)
        .map_err(|error| fail(error.to_string()))?;
    let svg = italics::lean(drawn.svg());
    if look.thins_dates && kind == Kind::Gantt {
        return Ok(dates::thin(&svg, &measured));
    }
    Ok(svg.into_owned())
}

/// merman follows Mermaid 12. Mermaid 11 has a plainer look, no least width for a box, and longer
/// lines in it.
fn settings(look: Look) -> Value {
    let theme = if look.is_dark { "dark" } else { "default" };
    let plain = json!({
        "look": "classic",
        "theme": theme,
        "layout": "dagre",
        "htmlLabels": false,
    });
    let with = |more: Value| {
        let mut settings = plain.clone();
        if let (Value::Object(settings), Value::Object(more)) = (&mut settings, more) {
            settings.extend(more);
        }
        settings
    };
    let boxes = with(json!({ "minNodeWidth": 0, "wrappingWidth": 200 }));
    with(json!({
        "securityLevel": "strict",
        "flowchart": boxes,
        "state": boxes,
        "class": plain,
        "er": plain,
        "requirement": plain,
        "mindmap": {
            "look": "classic",
            "theme": theme,
            "layout": "cose-bilkent",
            "layoutAlgorithm": "cose-bilkent",
        },
        "gantt": { "useWidth": look.page_width },
    }))
}
