//! Measures the text of a file.

use paseo_content::diff::Ruler;

use super::super::face::{Face, Fonts};

pub(super) struct Measure<'a> {
    pub fonts: &'a Fonts<'a>,
    pub face: Face,
    /// How wide each letter is, if all have the same width.
    pub fixed: Option<f64>,
}

/// How wide each letter is in a font where all have the same width.
pub(super) fn fixed_width(fonts: &Fonts, face: Face) -> Option<f64> {
    let width = |letter| f64::from(fonts.shape(letter, face).width);
    let first = width("M");
    let is_fixed = ["i", ".", " "]
        .into_iter()
        .all(|other| width(other) == first);
    is_fixed.then_some(first)
}

fn is_plain(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, b' '..=b'~'))
}

impl Ruler for Measure<'_> {
    fn width(&self, text: &str) -> f64 {
        match self.fixed {
            Some(width) if is_plain(text) => width * text.len() as f64,
            _ => self.fonts.shape(text, self.face).width.into(),
        }
    }

    /// Where the letters are drawn, so that the text is shaped only once.
    fn ends(&self, letters: &[&str]) -> Vec<f64> {
        let text = letters.concat();
        if let Some(width) = self.fixed
            && is_plain(&text)
        {
            // Also signs that are drawn as one are as wide as all of them.
            return (1..=letters.len())
                .map(|count| count as f64 * width)
                .collect();
        }
        let line = self.fonts.shape(&text, self.face);
        let mut end = 0;
        let ends = letters.iter().map(|letter| {
            end += letter.len();
            if end == text.len() {
                f64::from(line.width)
            } else {
                f64::from(line.x_for_index(end))
            }
        });
        ends.collect()
    }
}
