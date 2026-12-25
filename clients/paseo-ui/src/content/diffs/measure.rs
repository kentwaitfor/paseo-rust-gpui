//! Measures code for the page.

use std::cell::RefCell;
use std::collections::HashMap;

use paseo_content::diff::Ruler;

use super::super::face::{Face, Fonts};

/// How wide letters are that were measured before, in one font.
#[derive(Debug, Default)]
pub(super) struct Widths {
    letters: RefCell<HashMap<String, f64>>,
    /// How wide each letter is, if all have the same width.
    fixed: Option<f64>,
}

impl Widths {
    pub fn new(fonts: &Fonts, face: Face) -> Self {
        let width = |letter| f64::from(fonts.shape(letter, face).width);
        let first = width("M");
        let is_fixed = ["i", ".", " "]
            .into_iter()
            .all(|other| width(other) == first);
        Self {
            letters: RefCell::default(),
            fixed: is_fixed.then_some(first),
        }
    }
}

pub(super) struct Measure<'a> {
    pub fonts: &'a Fonts<'a>,
    pub face: Face,
    pub widths: &'a Widths,
}

impl Measure<'_> {
    fn shaped(&self, text: &str) -> f64 {
        self.fonts.shape(text, self.face).width.into()
    }
}

fn is_plain(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, b' '..=b'~'))
}

impl Ruler for Measure<'_> {
    fn width(&self, text: &str) -> f64 {
        if let Some(fixed) = self.widths.fixed
            && is_plain(text)
        {
            // Also signs that are drawn as one are as wide as all of them.
            return fixed * text.len() as f64;
        }
        if text.chars().nth(1).is_some() {
            return self.shaped(text);
        }
        if let Some(width) = self.widths.letters.borrow().get(text) {
            return *width;
        }
        let width = self.shaped(text);
        let mut letters = self.widths.letters.borrow_mut();
        letters.insert(text.to_owned(), width);
        width
    }
}
