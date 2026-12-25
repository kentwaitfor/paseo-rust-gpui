//! Writes a page as Markdown, as Turndown does with Paseo's own rules.

use std::ops::Range;

use super::page::{Element, Page, Part, Tag};
use crate::characters::{is_blank, is_space, trim};
use crate::markdown::{Align, Target, Task};

pub fn write(page: Page) -> String {
    let Page {
        mut parts,
        mut texts,
        ..
    } = page;
    dissolve(&mut parts);
    join_texts(&mut parts, &mut texts);
    Spaces {
        texts: &mut texts,
        last: None,
        keeps_first: false,
    }
    .collapse(&mut parts);
    let written = Writer { texts: &texts }.parts(&parts, &Tag::Plain);
    written
        .trim_start_matches(['\t', '\r', '\n'])
        .trim_end_matches(is_space)
        .to_owned()
}

/// Puts what is in an element without a meaning in its place.
fn dissolve(parts: &mut Vec<Part>) {
    let mut kept = Vec::with_capacity(parts.len());
    for part in std::mem::take(parts) {
        match part {
            Part::Element(mut element) => {
                dissolve(&mut element.parts);
                match element.tag {
                    Tag::Plain => kept.append(&mut element.parts),
                    _ => kept.push(Part::Element(element)),
                }
            }
            Part::Text(_) => kept.push(part),
        }
    }
    *parts = kept;
}

fn join_texts(parts: &mut Vec<Part>, texts: &mut [String]) {
    let mut last = None;
    parts.retain_mut(|part| match part {
        Part::Element(element) => {
            last = None;
            join_texts(&mut element.parts, texts);
            true
        }
        Part::Text(text) if texts[*text].is_empty() => false,
        Part::Text(text) => match last {
            Some(last) => {
                let more = std::mem::take(&mut texts[*text]);
                let last: &mut String = &mut texts[last];
                last.push_str(&more);
                false
            }
            None => {
                last = Some(*text);
                true
            }
        },
    });
}

/// Makes one space of several, also across elements, as a browser does.
struct Spaces<'a> {
    texts: &'a mut [String],
    last: Option<usize>,
    keeps_first: bool,
}

impl Spaces<'_> {
    fn collapse(mut self, parts: &mut Vec<Part>) {
        self.parts(parts);
        self.end_text();
        let texts = self.texts;
        drop_empty(parts, texts);
    }

    fn parts(&mut self, parts: &[Part]) {
        for part in parts {
            match part {
                Part::Text(text) => self.text(*text),
                Part::Element(element) => {
                    self.element(&element.tag);
                    if !matches!(element.tag, Tag::CodeBlock(_)) && !element.parts.is_empty() {
                        self.parts(&element.parts);
                        self.element(&element.tag);
                    }
                }
            }
        }
    }

    fn text(&mut self, text: usize) {
        let mut said = String::with_capacity(self.texts[text].len());
        for c in self.texts[text].chars() {
            match c {
                ' ' | '\r' | '\n' | '\t' if said.ends_with(' ') => {}
                ' ' | '\r' | '\n' | '\t' => said.push(' '),
                c => said.push(c),
            }
        }
        let is_after_space = self.last.is_none_or(|last| self.texts[last].ends_with(' '));
        if is_after_space && !self.keeps_first && said.starts_with(' ') {
            said.remove(0);
        }
        self.texts[text] = said;
        if !self.texts[text].is_empty() {
            self.last = Some(text);
        }
    }

    fn element(&mut self, tag: &Tag) {
        if tag.is_block() || *tag == Tag::Break {
            self.end_text();
            self.keeps_first = false;
        } else if tag.is_void() || matches!(tag, Tag::Math { .. }) {
            self.last = None;
            self.keeps_first = true;
        } else if self.last.is_some() {
            self.keeps_first = false;
        }
    }

    fn end_text(&mut self) {
        if let Some(last) = self.last.take()
            && self.texts[last].ends_with(' ')
        {
            self.texts[last].pop();
        }
    }
}

fn drop_empty(parts: &mut Vec<Part>, texts: &[String]) {
    parts.retain_mut(|part| match part {
        Part::Text(text) => !texts[*text].is_empty(),
        Part::Element(element) => {
            drop_empty(&mut element.parts, texts);
            true
        }
    });
}

struct Writer<'a> {
    texts: &'a [String],
}

impl Writer<'_> {
    fn parts(&self, parts: &[Part], parent: &Tag) -> String {
        let mut written = String::new();
        for (at, part) in parts.iter().enumerate() {
            match part {
                Part::Text(text) => join(&mut written, &self.texts[*text]),
                Part::Element(element) => {
                    join(&mut written, &self.element(element, parts, at, parent))
                }
            }
        }
        written
    }

    fn element(&self, element: &Element, siblings: &[Part], at: usize, parent: &Tag) -> String {
        let (tag, said) = (
            &element.tag,
            self.said(&element.parts, tag_source(&element.tag)),
        );
        let mut content = self.parts(&element.parts, tag);
        let (mut before, mut after) = ("", "");
        if !tag.is_block() {
            let edges = Edges::of(&said);
            let neighbor = |at: Option<usize>| match siblings.get(at?)? {
                Part::Text(text) => Some(self.texts[*text].clone()),
                Part::Element(element) if element.tag.is_block() => None,
                Part::Element(element) => Some(self.said(&element.parts, tag_source(&element.tag))),
            };
            let is_after_space =
                neighbor(at.checked_sub(1)).is_some_and(|text| text.ends_with(' '));
            let is_before_space = neighbor(Some(at + 1)).is_some_and(|text| text.starts_with(' '));
            before = &said[if is_after_space {
                edges.start_rest
            } else {
                edges.start
            }];
            after = &said[if is_before_space {
                edges.end_rest
            } else {
                edges.end
            }];
            if !before.is_empty() || !after.is_empty() {
                content = trim(&content).to_owned();
            }
        }
        let written = if is_empty(element, &said) {
            if tag.is_block() {
                "\n\n".to_owned()
            } else {
                String::new()
            }
        } else {
            let is_last = !siblings[at + 1..]
                .iter()
                .any(|part| matches!(part, Part::Element(_)));
            self.marked(element, content, at, parent, is_last)
        };
        [before, &written, after].concat()
    }

    fn marked(
        &self,
        element: &Element,
        content: String,
        at: usize,
        parent: &Tag,
        is_last: bool,
    ) -> String {
        let around = |mark: &str| {
            if is_blank(&content) {
                String::new()
            } else {
                format!("{mark}{content}{mark}")
            }
        };
        match &element.tag {
            Tag::Plain | Tag::Head | Tag::Body | Tag::FoundLink => content,
            Tag::Paragraph => format!("\n\n{content}\n\n"),
            Tag::Heading(level @ (1 | 2)) => {
                let line = if *level == 1 { "=" } else { "-" };
                let line = line.repeat(content.encode_utf16().count());
                format!("\n\n{content}\n{line}\n\n")
            }
            Tag::Heading(level) => format!("\n\n{} {content}\n\n", "#".repeat(usize::from(*level))),
            Tag::Quote => format!("\n\n{}\n\n", quoted(content.trim_matches('\n'))),
            Tag::Admonition(kind) => {
                let name = kind.name().to_uppercase();
                format!(
                    "\n\n{}\n\n",
                    quoted(&format!("[!{name}]\n{}", content.trim_matches('\n')))
                )
            }
            Tag::Bullets | Tag::Numbers { .. } if matches!(parent, Tag::Item(_)) && is_last => {
                format!("\n{content}")
            }
            Tag::Bullets | Tag::Numbers { .. } => format!("\n\n{content}\n\n"),
            Tag::Item(number) => {
                let item = item(&content);
                match number {
                    Some(number) => format!("{number}. {item}\n"),
                    None => format!("- {item}\n"),
                }
            }
            Tag::CodeBlock(language) => {
                let code = self.said(&element.parts, None);
                let fence = "`".repeat(fence_size(&code));
                let language = language.as_deref().unwrap_or_default();
                let code = code.strip_suffix('\n').unwrap_or(&code);
                format!("\n\n{fence}{language}\n{code}\n{fence}\n\n")
            }
            Tag::Code => inline_code(&content),
            Tag::Rule => "\n\n* * *\n\n".to_owned(),
            Tag::Break => "  \n".to_owned(),
            Tag::Image { url, .. } if url.is_empty() => String::new(),
            Tag::Image { url, description } => format!("![{}]({url})", attribute(description)),
            Tag::Strong => around("**"),
            Tag::Emphasis => around("_"),
            Tag::Strikethrough => format!("~~{content}~~"),
            Tag::Table => format!("\n\n{}\n\n", content.replacen("\n\n", "\n", 1)),
            Tag::Row if *parent == Tag::Head => {
                let borders = element.parts.iter().enumerate().map(|(at, part)| {
                    let border = match part {
                        Part::Element(Element {
                            tag: Tag::HeadCell(align),
                            ..
                        }) => match align {
                            Align::Unset | Align::Left => ":--",
                            Align::Center => ":-:",
                            Align::Right => "--:",
                        },
                        _ => "---",
                    };
                    cell(border, at)
                });
                format!("\n{content}\n{}", borders.collect::<String>())
            }
            Tag::Row => format!("\n{content}"),
            Tag::HeadCell(_) | Tag::Cell(_) => cell(&in_one_line(&content.replace('|', "\\|")), at),
            Tag::Link(Target { url, title }) => {
                let title = attribute(title.as_deref().unwrap_or_default());
                if title.is_empty() {
                    format!("[{content}]({url})")
                } else {
                    format!("[{content}]({url} \"{title}\")")
                }
            }
            Tag::Math {
                source,
                is_block: true,
            } => format!("\n\n{source}\n\n"),
            Tag::Math {
                source,
                is_block: false,
            } => source.clone(),
            Tag::Checkbox(task) if matches!(parent, Tag::Item(_)) => match task {
                Task::Open => "[ ] ".to_owned(),
                Task::Done => "[x] ".to_owned(),
            },
            Tag::Checkbox(_) => String::new(),
        }
    }

    /// All text in some parts.
    fn said(&self, parts: &[Part], source: Option<&str>) -> String {
        let texts = parts.iter().map(|part| match part {
            Part::Text(text) => self.texts[*text].clone(),
            Part::Element(element) => self.said(&element.parts, tag_source(&element.tag)),
        });
        source.map(str::to_owned).into_iter().chain(texts).collect()
    }
}

fn tag_source(tag: &Tag) -> Option<&str> {
    match tag {
        Tag::Math { source, .. } => Some(source),
        _ => None,
    }
}

fn join(written: &mut String, more: &str) {
    let kept = written.trim_end_matches('\n').len();
    let next = more.trim_start_matches('\n');
    let lines = (written.len() - kept).max(more.len() - next.len()).min(2);
    written.truncate(kept);
    written.push_str(&"\n\n"[..lines]);
    written.push_str(next);
}

/// Whether nothing of an element can be seen.
fn is_empty(element: &Element, said: &str) -> bool {
    fn counts(tag: &Tag) -> bool {
        tag.is_void()
            || matches!(tag, Tag::Link(_) | Tag::FoundLink)
            || tag.is_table() && *tag != Tag::Row
    }
    fn has_any(parts: &[Part]) -> bool {
        parts.iter().any(|part| match part {
            Part::Element(element) => counts(&element.tag) || has_any(&element.parts),
            Part::Text(_) => false,
        })
    }
    !counts(&element.tag) && is_blank(said) && !has_any(&element.parts)
}

/// The spaces at both ends of a text. The ones that a browser would join with others are left out of the rest.
struct Edges {
    start: Range<usize>,
    start_rest: Range<usize>,
    end: Range<usize>,
    end_rest: Range<usize>,
}

impl Edges {
    fn of(text: &str) -> Self {
        let is_plain = |c| matches!(c, ' ' | '\t' | '\r' | '\n');
        let rest = text.trim_start_matches(is_space);
        let start = text.len() - rest.len();
        let plain = text.len() - text.trim_start_matches(is_plain).len();
        let end = if rest.is_empty() {
            text.len()
        } else {
            text.trim_end_matches(is_space).len()
        };
        let end_plain = text.trim_end_matches(is_plain).len().max(end);
        Self {
            start: 0..start,
            start_rest: plain..start,
            end: end..text.len(),
            end_rest: end..end_plain,
        }
    }
}

fn quoted(text: &str) -> String {
    let lines: Vec<_> = text.split('\n').map(|line| format!("> {line}")).collect();
    lines.join("\n")
}

/// The lines of an item after its first, moved to the right, except for empty ones.
fn item(content: &str) -> String {
    let content = content.trim_start_matches('\n');
    let text = content.trim_end_matches('\n');
    let mut item = String::with_capacity(content.len());
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            item.push('\n');
            if !line.is_empty() {
                item.push_str("    ");
            }
        }
        item.push_str(line);
    }
    if text.len() < content.len() {
        item.push('\n');
    }
    item
}

/// Longer than any fence in the code.
fn fence_size(code: &str) -> usize {
    let fences = code
        .split(['\n', '\r'])
        .map(|line| line.len() - line.trim_start_matches('`').len());
    fences
        .filter(|size| *size >= 3)
        .map(|size| size + 1)
        .max()
        .unwrap_or(3)
}

fn inline_code(content: &str) -> String {
    if content.is_empty() {
        return String::new();
    }
    let content = content.replace("\r\n", " ").replace(['\n', '\r'], " ");
    let is_padded =
        content.starts_with(' ') && content.ends_with(' ') && !content.trim_matches(' ').is_empty();
    let needs_space = content.starts_with('`') || content.ends_with('`') || is_padded;
    let space = if needs_space { " " } else { "" };
    let runs: Vec<usize> = content.split(|c| c != '`').map(str::len).collect();
    let mut size = 1;
    while runs.contains(&size) {
        size += 1;
    }
    let mark = "`".repeat(size);
    format!("{mark}{space}{content}{space}{mark}")
}

fn cell(content: &str, at: usize) -> String {
    let start = if at == 0 { "| " } else { " " };
    format!("{start}{content} |")
}

/// A row is one line, so a line break in it is written as HTML.
fn in_one_line(content: &str) -> String {
    let mut lines = content.split('\n');
    let last = lines.next_back().unwrap_or_default();
    let mut joined: String = lines
        .map(|line| format!("{}<br>", line.trim_end_matches(' ')))
        .collect();
    joined.push_str(last);
    joined
}

/// Without empty lines, which would end the paragraph.
fn attribute(value: &str) -> String {
    let mut kept = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('\n') {
        kept.push_str(&rest[..at]);
        kept.push('\n');
        rest = rest[at..].trim_start_matches(is_space);
    }
    kept.push_str(rest);
    kept
}
