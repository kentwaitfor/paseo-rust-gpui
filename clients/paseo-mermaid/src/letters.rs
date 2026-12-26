//! How large text is.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use merman::svg::{LineTextMeasurer, LineTextMetrics, TextStyle};

use crate::italics;
use crate::kind::Kind;

/// The font of a text, as SVG names it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font<'a> {
    /// The families, the first one that there is counts.
    pub family: &'a str,
    pub size: f64,
    pub weight: &'a str,
}

/// How far letters go from their line, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    pub above: f64,
    pub below: f64,
}

/// Knows the letters that the SVG will be drawn with.
pub trait Letters: Send + Sync + 'static {
    fn width(&self, text: &str, font: Font) -> f64;

    fn reach(&self, font: Font) -> Reach;
}

const FAMILY: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
/// How high a line in a box is, for a font of one point.
const LINE: Reach = Reach {
    above: 1.2,
    below: 0.3,
};

type Widths = HashMap<(String, String, u64, String), f64>;

pub(crate) struct Measured<L> {
    letters: Arc<L>,
    kind: Kind,
    /// Most texts are asked for more than once.
    widths: Arc<Mutex<Widths>>,
}

impl<L> Clone for Measured<L> {
    fn clone(&self) -> Self {
        Self {
            letters: self.letters.clone(),
            kind: self.kind,
            widths: self.widths.clone(),
        }
    }
}

impl<L: Letters> Measured<L> {
    pub fn new(letters: L, kind: Kind) -> Self {
        Self {
            letters: Arc::new(letters),
            kind,
            widths: Arc::default(),
        }
    }

    pub fn width(&self, text: &str, font: Font) -> f64 {
        let text = italics::unmarked(text);
        if text.is_empty() {
            return 0.;
        }
        let Font { family, weight, .. } = font;
        let key = (
            text.clone().into_owned(),
            family.to_owned(),
            font.size.to_bits(),
            weight.to_owned(),
        );
        let Ok(mut widths) = self.widths.lock() else {
            return self.letters.width(&text, font);
        };
        let ask = || self.letters.width(&text, font);
        *widths.entry(key).or_insert_with(ask)
    }

    /// Mermaid makes boxes for whole lines, and in other diagrams only for the letters.
    fn reach(&self, font: Font) -> Reach {
        match self.kind {
            Kind::Flowchart | Kind::State | Kind::Class | Kind::Entities => Reach {
                above: LINE.above * font.size,
                below: LINE.below * font.size,
            },
            Kind::Mindmap | Kind::Gantt | Kind::Other => self.letters.reach(font),
        }
    }
}

impl<L: Letters> LineTextMeasurer for Measured<L> {
    fn measure_line(&self, text: &str, style: &TextStyle) -> Option<LineTextMetrics> {
        let font = Font {
            family: style.font_family.as_deref().unwrap_or(FAMILY),
            size: style.font_size,
            weight: style.font_weight.as_deref().unwrap_or("normal"),
        };
        let Reach { above, below } = self.reach(font);
        Some(LineTextMetrics::new(self.width(text, font), above, below))
    }
}
