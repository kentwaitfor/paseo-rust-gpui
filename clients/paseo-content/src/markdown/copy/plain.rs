//! Writes what is selected without any marks, as a browser does by itself.
//!
//! The original leaves copying to the browser when a selection goes from one message into another one, or into anything
//! else in a chat.

use std::ops::Range;

use super::Spot;
use super::page::{Element, Page, Part, Tag};
use crate::markdown::Node;

/// Collects the texts that are selected, each of which starts on a line of its own.
#[derive(Clone, Debug, Default)]
pub struct Plain {
    text: String,
    /// How many line breaks come before the next text, if there is one.
    lines: usize,
    /// The next text is in another cell of a table.
    is_in_next_cell: bool,
}

impl Plain {
    /// Adds what is selected of a document.
    pub fn document(&mut self, document: &Node, range: Range<Spot>) {
        let mut page = Page::of(document);
        let parts = std::mem::take(&mut page.parts);
        self.end_line();
        self.parts(&parts, &mut page, &range);
        self.end_line();
    }

    pub fn text(&mut self, text: &str) {
        self.end_line();
        self.push(text);
        self.end_line();
    }

    /// Everything, if there is anything.
    pub fn finish(self) -> Option<String> {
        (!self.text.is_empty()).then_some(self.text)
    }

    fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let is_in_next_cell = std::mem::take(&mut self.is_in_next_cell);
        match std::mem::take(&mut self.lines) {
            0 if is_in_next_cell => self.text.push('\t'),
            lines => self.text.extend(std::iter::repeat_n('\n', lines)),
        }
        self.text.push_str(text);
    }

    fn end_line(&mut self) {
        self.space(1);
    }

    /// Leaves at least so many line breaks before the next text.
    fn space(&mut self, lines: usize) {
        if !self.text.is_empty() {
            self.lines = self.lines.max(lines);
        }
    }

    fn parts(&mut self, parts: &[Part], page: &mut Page, range: &Range<Spot>) {
        for part in parts {
            match part {
                Part::Text(text) => {
                    page.clip(*text, range);
                    self.push(&page.texts[*text]);
                }
                Part::Element(element) => self.element(element, page, range),
            }
        }
    }

    fn element(&mut self, element: &Element, page: &mut Page, range: &Range<Spot>) {
        let start = Spot {
            leaf: element.leaves.start,
            at: 0,
        };
        let is_selected = range.start <= start && start < range.end;
        match &element.tag {
            Tag::Break if is_selected => return self.push("\n"),
            Tag::Math { source, is_block } if is_selected => {
                let source = source.trim_matches(['$', '\n']);
                return if *is_block {
                    self.text(source);
                } else {
                    self.push(source);
                };
            }
            _ => {}
        }
        let is_block = element.tag.is_block();
        match element.tag {
            Tag::Cell(_) | Tag::HeadCell(_) => self.is_in_next_cell = !self.text.is_empty(),
            Tag::Quote => {
                self.end_line();
                // For the button that copies the quote.
                self.space(self.lines + 1);
            }
            _ if is_block => self.end_line(),
            _ => {}
        }
        self.parts(&element.parts, page, range);
        match element.tag {
            Tag::Cell(_) | Tag::HeadCell(_) => {}
            // Code has a button at its end.
            Tag::Paragraph | Tag::CodeBlock(_) => self.space(2),
            _ if is_block => self.end_line(),
            _ => {}
        }
    }
}
