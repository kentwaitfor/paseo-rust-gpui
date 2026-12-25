use super::elements::{ElementId, Elements};
use super::links;
use super::nodes::Kind;
use super::*;
use crate::languages::letters::Letters;
use crate::stream::pattern::regex;

const MAX_ENTITY: usize = 30;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delimits {
    /// Emphasis with this character.
    Emphasis(i32),
    Link,
    Image,
}

/// Something that starts or ends an element, if the other side is there too.
#[derive(Clone, Copy)]
struct Delimiter {
    delimits: Delimits,
    from: usize,
    to: usize,
    can_open: bool,
    can_close: bool,
}

#[derive(Clone, Copy)]
enum Part {
    Element(ElementId),
    Delimiter(Delimiter),
    /// It is part of an element now, or can't be a delimiter anymore.
    Gone,
}

/// Reads the text of a block. Places are counted from the start of the file, where the text is at `offset`.
pub struct Inline<'a> {
    elements: &'a mut Elements,
    text: &'a [u16],
    offset: usize,
    parts: Vec<Part>,
}

/// Finds what is in the text of a block.
pub fn read(elements: &mut Elements, text: &[u16], offset: usize) -> Vec<ElementId> {
    let mut inline = Inline {
        elements,
        text,
        offset,
        parts: Vec::new(),
    };
    let mut place = offset;
    while place < offset + text.len() {
        place = inline.read_at(place).unwrap_or(place + 1);
    }
    inline.resolve(0)
}

impl Inline<'_> {
    fn end(&self) -> usize {
        self.offset + self.text.len()
    }

    fn at(&self, place: usize) -> i32 {
        place
            .checked_sub(self.offset)
            .map_or(-1, |place| at(self.text, place))
    }

    fn after(&self, place: usize) -> &[u16] {
        self.text.get(place - self.offset..).unwrap_or_default()
    }

    fn skip_blanks(&self, place: usize) -> usize {
        skip_blanks(self.text, place - self.offset) + self.offset
    }

    fn add(&mut self, kind: Kind, from: usize, to: usize) -> Option<usize> {
        let element = self.elements.add(kind, from, to);
        self.parts.push(Part::Element(element));
        Some(to)
    }

    fn add_with(
        &mut self,
        kind: Kind,
        from: usize,
        to: usize,
        inner: Vec<ElementId>,
    ) -> Option<usize> {
        let element = self.elements.add_with(kind, from, to, inner);
        self.parts.push(Part::Element(element));
        Some(to)
    }

    fn delimit(&mut self, delimits: Delimits, from: usize, to: usize) -> Option<usize> {
        self.parts.push(Part::Delimiter(Delimiter {
            delimits,
            from,
            to,
            can_open: true,
            can_close: false,
        }));
        Some(to)
    }

    /// Reads what starts here, and returns where it ends.
    fn read_at(&mut self, start: usize) -> Option<usize> {
        let next = self.at(start + 1);
        match u8::try_from(self.at(start)).map(char::from).ok()? {
            '\\' if start + 1 < self.end() => {
                let is_sign = u8::try_from(next).is_ok_and(|c| c.is_ascii_punctuation());
                if is_sign {
                    self.add(Kind::Escape, start, start + 2)
                } else if next == NEW_LINE {
                    self.add(Kind::HardBreak, start, start + 2)
                } else {
                    None
                }
            }
            '&' => {
                let rest = self.after(start + 1);
                let rest = &rest[..rest.len().min(MAX_ENTITY)];
                let found = regex!(i r"^(?:#\d+|#x[a-f\d]+|\w+);").find(rest)?;
                self.add(Kind::Entity, start, start + 1 + found.length())
            }
            '`' => self.code(start),
            '<' if start + 1 < self.end() => self.tag(start),
            '*' | '_' => self.emphasis(start),
            ' ' => {
                let spaces = self.after(start).iter().take_while(|unit| **unit == 32);
                let end = start + spaces.count();
                (self.at(end) == NEW_LINE && end >= start + 2)
                    .then(|| self.add(Kind::HardBreak, start, end + 1))?
            }
            '[' => self.delimit(Delimits::Link, start, start + 1),
            '!' if next == ch('[') => self.delimit(Delimits::Image, start, start + 2),
            ']' => self.link_end(start),
            _ => None,
        }
    }

    fn code(&mut self, start: usize) -> Option<usize> {
        if start > 0 && self.at(start.checked_sub(1)?) == ch('`') {
            return None;
        }
        let is_mark = |unit: &&u16| i32::from(**unit) == ch('`');
        let size = self.after(start).iter().take_while(is_mark).count();
        let mut found = 0;
        for place in start + size..self.end() {
            if self.at(place) != ch('`') {
                found = 0;
                continue;
            }
            found += 1;
            if found == size && self.at(place + 1) != ch('`') {
                let end = place + 1;
                let marks = vec![
                    self.elements.add(Kind::CodeMark, start, start + size),
                    self.elements.add(Kind::CodeMark, end - size, end),
                ];
                return self.add_with(Kind::InlineCode, start, end, marks);
            }
        }
        None
    }

    fn tag(&mut self, start: usize) -> Option<usize> {
        let after = self.after(start + 1);
        let url = regex!(i r"^(?:[a-z][-\w+.]+:[^\s>]+|[a-z\d.!#$%&'*+/=?^_`{|}~-]+@[a-z\d](?:[a-z\d-]{0,61}[a-z\d])?(?:\.[a-z\d](?:[a-z\d-]{0,61}[a-z\d])?)*)>");
        if let Some(found) = url.find(after) {
            let last = start + found.length();
            let inner = vec![
                self.elements.add(Kind::LinkMark, start, start + 1),
                self.elements.add(Kind::Url, start + 1, last),
                self.elements.add(Kind::LinkMark, last, last + 1),
            ];
            return self.add_with(Kind::Autolink, start, last + 1, inner);
        }
        for (kind, pattern) in [
            (Kind::Comment, regex!(r"^!--[^>](?:-[^-]|[^-])*?-->")),
            (Kind::ProcessingInstruction, regex!(r"^\?[^]*?\?>")),
            (
                Kind::HTMLTag,
                regex!(
                    r#"^(?:![A-Z][^]*?>|!\[CDATA\[[^]*?\]\]>|\/\s*[a-zA-Z][\w-]*\s*>|\s*[a-zA-Z][\w-]*(\s+[a-zA-Z:_][\w-.:]*(?:\s*=\s*(?:[^\s"'=<>`]+|'[^']*'|"[^"]*"))?)*\s*(\/\s*)?>)"#
                ),
            ),
        ] {
            if let Some(found) = pattern.find(after) {
                return self.add(kind, start, start + 1 + found.length());
            }
        }
        None
    }

    fn emphasis(&mut self, start: usize) -> Option<usize> {
        let mark = self.at(start);
        let is_mark = |unit: &&u16| i32::from(**unit) == mark;
        let end = start + self.after(start).iter().take_while(is_mark).count();
        let before = start.checked_sub(1).map_or(-1, |place| self.at(place));
        let after = self.at(end);
        let is_sign = |c| Letters::Sign.has(c);
        let is_gap = |c| c == -1 || is_space(c);
        let opens = !is_gap(after) && (!is_sign(after) || is_gap(before) || is_sign(before));
        let closes = !is_gap(before) && (!is_sign(before) || is_gap(after) || is_sign(after));
        let is_star = mark == ch('*');
        self.parts.push(Part::Delimiter(Delimiter {
            delimits: Delimits::Emphasis(mark),
            from: start,
            to: end,
            can_open: opens && (is_star || !closes || is_sign(before)),
            can_close: closes && (is_star || !opens || is_sign(after)),
        }));
        Some(end)
    }

    fn link_end(&mut self, start: usize) -> Option<usize> {
        let mut parts = self.parts.iter().enumerate().rev();
        let (index, open) = parts.find_map(|(index, part)| match part {
            Part::Delimiter(open) if matches!(open.delimits, Delimits::Link | Delimits::Image) => {
                Some((index, *open))
            }
            _ => None,
        })?;
        let is_empty = self.skip_blanks(open.to) == start;
        let has_target = [ch('('), ch('[')].contains(&self.at(start + 1));
        if !open.can_open || is_empty && !has_target {
            self.parts[index] = Part::Gone;
            return None;
        }
        let content = self.resolve(index);
        self.parts.truncate(index);
        if open.delimits == Delimits::Link {
            // A link can't be in another one.
            for part in &mut self.parts {
                if let Part::Delimiter(delimiter) = part
                    && delimiter.delimits == Delimits::Link
                {
                    delimiter.can_open = false;
                }
            }
        }
        self.link(content, open, start + 1)
    }

    /// Reads what follows the text of a link or an image, which ends at `start`.
    fn link(&mut self, content: Vec<ElementId>, open: Delimiter, start: usize) -> Option<usize> {
        let mut end = start;
        let mut inner = vec![self.elements.add(Kind::LinkMark, open.from, open.to)];
        inner.extend(content);
        inner.push(self.elements.add(Kind::LinkMark, start - 1, start));
        let (text, offset) = (self.text, self.offset);
        let next = self.at(start);
        if next == ch('(') {
            let mut place = self.skip_blanks(start + 1);
            let url = links::url(self.elements, text, place - offset, offset).element();
            let mut title = None;
            if let Some(url) = url {
                let url_end = self.elements.get(url).to;
                place = self.skip_blanks(url_end);
                if place != url_end {
                    title = links::title(self.elements, text, place - offset, offset).element();
                    if let Some(title) = title {
                        place = self.skip_blanks(self.elements.get(title).to);
                    }
                }
            }
            if self.at(place) == ch(')') {
                end = place + 1;
                inner.push(self.elements.add(Kind::LinkMark, start, start + 1));
                inner.extend(url);
                inner.extend(title);
                inner.push(self.elements.add(Kind::LinkMark, place, end));
            }
        } else if next == ch('[') {
            let label = links::label(self.elements, text, start - offset, offset, false);
            if let Some(label) = label.element() {
                inner.push(label);
                end = self.elements.get(label).to;
            }
        }
        let kind = if open.delimits == Delimits::Link {
            Kind::Link
        } else {
            Kind::Image
        };
        self.add_with(kind, open.from, end, inner)
    }

    /// Matches the delimiters of emphasis from this part on, and returns the elements that result.
    fn resolve(&mut self, from: usize) -> Vec<ElementId> {
        let mut index = from;
        while index < self.parts.len() {
            self.close(from, index);
            index += 1;
        }
        let parts = self.parts[from..].iter();
        parts
            .filter_map(|part| match part {
                Part::Element(element) => Some(*element),
                _ => None,
            })
            .collect()
    }

    /// Makes an element, if there is a delimiter here that closes another one.
    fn close(&mut self, from: usize, index: usize) {
        let Part::Delimiter(close) = self.parts[index] else {
            return;
        };
        if !close.can_close {
            return;
        }
        let size = close.to - close.from;
        // Markers that can be both ends must not add up to a multiple of three.
        let fits = |open: &Delimiter| {
            let open_size = open.to - open.from;
            open.can_open
                && open.delimits == close.delimits
                && !((close.can_open || open.can_close)
                    && (open_size + size).is_multiple_of(3)
                    && !(open_size.is_multiple_of(3) && size.is_multiple_of(3)))
        };
        let mut before = self.parts[from..index].iter().enumerate().rev();
        let Some((opener, open)) = before.find_map(|(place, part)| match part {
            Part::Delimiter(open) if fits(open) => Some((from + place, *open)),
            _ => None,
        }) else {
            return;
        };
        let used = size.min(open.to - open.from).min(2);
        let (start, end) = (open.to - used, close.from + used);
        let mut inner = vec![self.elements.add(Kind::EmphasisMark, start, open.to)];
        for part in &mut self.parts[opener + 1..index] {
            if let Part::Element(element) = part {
                inner.push(*element);
            }
            *part = Part::Gone;
        }
        inner.push(self.elements.add(Kind::EmphasisMark, close.from, end));
        let kind = if used == 1 {
            Kind::Emphasis
        } else {
            Kind::StrongEmphasis
        };
        let element = Part::Element(self.elements.add_with(kind, start, end, inner));
        self.parts[opener] = if open.from == start {
            Part::Gone
        } else {
            Part::Delimiter(Delimiter { to: start, ..open })
        };
        if close.to == end {
            self.parts[index] = element;
        } else {
            self.parts[index] = Part::Delimiter(Delimiter { from: end, ..close });
            self.parts.insert(index, element);
        }
    }
}
