use super::elements::{ElementId, Elements};
use super::links::{self, Found};
use super::nodes::Kind;
use super::*;

/// A block of text that is being read line by line.
pub struct Leaf {
    pub start: usize,
    pub text: Vec<u16>,
    /// Marks of the blocks around, between its lines.
    pub marks: Vec<ElementId>,
    pub definition: Option<Definition>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Label,
    Url,
    Title,
    End,
}

/// What a link refers to. A text that starts with a bracket can be one, and each new line can show that it ended
/// before, or that it is none.
pub struct Definition {
    /// What is expected next.
    stage: Stage,
    pub elements: Vec<ElementId>,
    place: usize,
    start: usize,
}

impl Definition {
    pub fn new(start: usize) -> Self {
        Self {
            stage: Stage::Label,
            elements: Vec::new(),
            place: 0,
            start,
        }
    }

    /// Whether all of the text is one.
    pub fn is_whole(&self, text: &[u16]) -> bool {
        matches!(self.stage, Stage::Title | Stage::End)
            && skip_blanks(text, self.place) == text.len()
    }

    fn go_on(&mut self, elements: &Elements, found: ElementId, stage: Stage) {
        self.place = elements.get(found).to - self.start;
        self.elements.push(found);
        self.stage = stage;
    }

    /// Reads on in a text with more lines. Returns none if it is no definition, and otherwise where it ends, if that
    /// is before the end of the text.
    pub fn advance(&mut self, elements: &mut Elements, text: &[u16]) -> Option<Option<usize>> {
        loop {
            match self.stage {
                Stage::Label => {
                    match links::label(elements, text, self.place, self.start, true) {
                        Found::Yes(label) => self.go_on(elements, label, Stage::Url),
                        Found::Unfinished => return Some(None),
                        Found::No => return None,
                    }
                    if at(text, self.place) != ch(':') {
                        return None;
                    }
                    let place = self.place + self.start;
                    self.elements
                        .push(elements.add(Kind::LinkMark, place, place + 1));
                    self.place += 1;
                }
                Stage::Url => {
                    let place = skip_blanks(text, self.place);
                    match links::url(elements, text, place, self.start) {
                        Found::Yes(url) => self.go_on(elements, url, Stage::Title),
                        Found::Unfinished => return Some(None),
                        Found::No => return None,
                    }
                }
                Stage::Title => {
                    let place = skip_blanks(text, self.place);
                    let title = (place > self.place)
                        .then(|| links::title(elements, text, place, self.start).element())
                        .flatten();
                    let end = title.and_then(|title| {
                        let end = line_end(text, elements.get(title).to - self.start)?;
                        self.go_on(elements, title, Stage::End);
                        Some(end)
                    });
                    let end = end.or_else(|| line_end(text, self.place));
                    return Some(end.filter(|end| *end < text.len()));
                }
                Stage::End => {
                    return Some(line_end(text, self.place).filter(|end| *end < text.len()));
                }
            }
        }
    }
}

/// Where the line ends, if only blanks follow.
fn line_end(text: &[u16], place: usize) -> Option<usize> {
    for (place, unit) in text.iter().enumerate().skip(place) {
        let c = i32::from(*unit);
        if c == NEW_LINE {
            return Some(place);
        }
        if !is_blank(c) {
            return None;
        }
    }
    Some(text.len())
}
