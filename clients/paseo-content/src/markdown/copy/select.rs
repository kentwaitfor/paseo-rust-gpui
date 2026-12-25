//! Takes the selected part out of a page. A mark stays only if all that it marks is selected.

use std::ops::Range;

use super::Spot;
use super::page::{Element, Page, Part, Tag};

impl Page {
    /// Code of which only a part is selected, as it is. Nothing else may be selected.
    pub fn selected_code(&self, range: &Range<Spot>) -> Option<String> {
        let is_alone = |edge: Spot| {
            region(&self.parts, edge.leaf).is_some_and(|region| {
                let (start, end) = (start_of(region), end_of(region));
                !(range.start < start && self.shows_something(range.start..start))
                    && !(range.end > end && self.shows_something(end..range.end))
            })
        };
        if !is_alone(range.start) && !is_alone(range.end) {
            return None;
        }
        let code = self.text_in(range);
        let code = without_last_lines(&code);
        (!code.is_empty()).then(|| code.to_owned())
    }

    /// Everything.
    pub fn whole(&mut self) -> Vec<Part> {
        let mut parts = std::mem::take(&mut self.parts);
        number(&mut parts);
        parts
    }

    pub fn select(&mut self, range: &Range<Spot>) -> Vec<Part> {
        let parts = std::mem::take(&mut self.parts);
        let mut selected = self.selected(parts, range);
        number(&mut selected);
        selected
    }

    fn selected(&mut self, parts: Vec<Part>, range: &Range<Spot>) -> Vec<Part> {
        let mut selected = Vec::new();
        for part in parts {
            match part {
                Part::Text(text) => {
                    self.clip(text, range);
                    selected.push(part);
                }
                Part::Element(element) if is_touched(&element, range) => {
                    selected.extend(self.selected_element(element, range));
                }
                Part::Element(_) => {}
            }
        }
        selected
    }

    fn selected_element(&mut self, mut element: Element, range: &Range<Spot>) -> Vec<Part> {
        let is_kept = self.is_kept(&element, range);
        let holds_all = holds(&element, range.start) && holds(&element, range.end);
        if let Tag::Numbers { start } = &mut element.tag {
            let first = items(&element.parts).position(|item| self.is_item_selected(item, range));
            *start += first.unwrap_or_default() as i64;
        }
        let parts = self.selected(std::mem::take(&mut element.parts), range);
        if is_kept {
            if element.tag == Tag::Table && !has_all_columns(&parts) {
                return self.without_table(parts);
            }
            return vec![Part::Element(Element { parts, ..element })];
        }
        let is_apart = matches!(
            element.tag,
            Tag::Item(_) | Tag::Quote | Tag::CodeBlock(_) | Tag::Heading(_)
        );
        if is_apart && !holds_all {
            return vec![Part::Element(Element {
                tag: Tag::Paragraph,
                parts,
                ..element
            })];
        }
        parts
    }

    fn is_kept(&self, element: &Element, range: &Range<Spot>) -> bool {
        let (holds_start, holds_end) = (holds(element, range.start), holds(element, range.end));
        let holds_all = holds_start && holds_end;
        match &element.tag {
            Tag::Plain => false,
            Tag::Paragraph | Tag::Image { .. } | Tag::Checkbox(_) => true,
            tag if tag.is_table() => true,
            Tag::CodeBlock(_) => !holds_all,
            tag if tag.is_list() => items(&element.parts).any(|item| {
                self.is_item_selected(item, range) && self.is_all_selected(item, range)
            }),
            // What comes before its text, such as its bullet, is not selected then.
            Tag::Item(_) => !holds_start && self.is_all_selected(element, range),
            _ => !holds_all && self.is_all_selected(element, range),
        }
    }

    fn is_item_selected(&self, item: &Element, range: &Range<Spot>) -> bool {
        holds(item, range.start) || holds(item, range.end) || self.is_all_selected(item, range)
    }

    fn is_all_selected(&self, element: &Element, range: &Range<Spot>) -> bool {
        let (start, end) = (start_of(element), end_of(element));
        !(range.start > start && self.shows_something(start..range.start))
            && !(range.end < end && self.shows_something(range.end..end))
    }

    /// What is in the cells of a table that can't be one any more, because its columns have no titles.
    fn without_table(&mut self, parts: Vec<Part>) -> Vec<Part> {
        let mut contents = Vec::new();
        for cell in cells(parts) {
            if !contents.is_empty() {
                contents.push(self.add_text("\n"));
            }
            contents.extend(cell.parts);
        }
        contents
    }
}

fn start_of(element: &Element) -> Spot {
    Spot {
        leaf: element.leaves.start,
        at: 0,
    }
}

/// The start of what follows.
fn end_of(element: &Element) -> Spot {
    Spot {
        leaf: element.leaves.end,
        at: 0,
    }
}

fn holds(element: &Element, spot: Spot) -> bool {
    element.leaves.contains(&spot.leaf)
}

fn is_touched(element: &Element, range: &Range<Spot>) -> bool {
    let leaves = &element.leaves;
    if leaves.is_empty() {
        return range.start.leaf < leaves.start && leaves.start <= range.end.leaf;
    }
    leaves.start <= range.end.leaf && range.start.leaf < leaves.end
}

fn elements(parts: &[Part]) -> impl Iterator<Item = &Element> {
    parts.iter().filter_map(|part| match part {
        Part::Element(element) => Some(element),
        Part::Text(_) => None,
    })
}

fn items(parts: &[Part]) -> impl Iterator<Item = &Element> {
    elements(parts).filter(|element| matches!(element.tag, Tag::Item(_)))
}

/// The smallest code around a leaf, or the block that it is in.
fn region(parts: &[Part], leaf: usize) -> Option<&Element> {
    let element = elements(parts).find(|element| element.leaves.contains(&leaf))?;
    match element.tag {
        Tag::CodeBlock(_) | Tag::Code => Some(element),
        _ => region(&element.parts, leaf),
    }
}

/// Without line breaks at the end, and what is on the last line if nothing can be seen there. Pasting a last line break
/// into a terminal would run the last line.
fn without_last_lines(code: &str) -> &str {
    let mut code = code;
    loop {
        let shorter = code.trim_end_matches([' ', '\t']);
        let Some(shorter) = shorter.strip_suffix('\n') else {
            return code;
        };
        code = shorter.strip_suffix('\r').unwrap_or(shorter);
    }
}

fn number(parts: &mut [Part]) {
    for part in parts {
        let Part::Element(Element { tag, parts, .. }) = part else {
            continue;
        };
        if let Tag::Numbers { start } = tag {
            let elements = parts.iter_mut().filter_map(|part| match part {
                Part::Element(element) => Some(element),
                Part::Text(_) => None,
            });
            for (number, element) in (*start..).zip(elements) {
                if let Tag::Item(place) = &mut element.tag {
                    *place = Some(number);
                }
            }
        }
        number(parts);
    }
}

fn has_all_columns(table: &[Part]) -> bool {
    let rows = |tag| {
        let part = elements(table).filter(move |part| part.tag == tag);
        part.flat_map(|part| elements(&part.parts))
    };
    let titles = rows(Tag::Head).map(|row| row.parts.len()).sum();
    titles > 0 && rows(Tag::Body).all(|row| row.parts.len() <= titles)
}

fn cells(parts: Vec<Part>) -> Vec<Element> {
    let mut found = Vec::new();
    for part in parts {
        match part {
            Part::Element(element) if matches!(element.tag, Tag::Cell(_) | Tag::HeadCell(_)) => {
                found.push(element);
            }
            Part::Element(element) => found.extend(cells(element.parts)),
            Part::Text(_) => {}
        }
    }
    found
}
