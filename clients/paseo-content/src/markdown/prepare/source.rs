//! Changes a text so that the reader shows it as intended: images on lines of their own, tables right after a
//! paragraph, characters written as `&lt;`, and links that may not be opened.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use super::{
    html::{CELL_BREAK, escape_label, normalize},
    math::{Adapted, adapt, is_in},
};
use crate::{
    characters::{at, is_space},
    links::{Context, Finder, Link, classify, https_only},
    markdown::{
        recognize::Recognition,
        syntax::{Extensions, Kind, Node, NodeId, Target, Tree, decode, outline},
    },
};

/// The address of an image that is still being loaded.
pub const PENDING_IMAGE: &str = "paseo-pending-image:";

/// What the links and images of a text may lead to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Destinations {
    /// Files of the workspace, and any address.
    #[default]
    Workspace,
    /// Only `https://` addresses, for text that comes from outside.
    Https,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options<'a> {
    pub workspace: Option<&'a str>,
    /// The commands of the agent, which are links in code such as `/review`.
    pub commands: &'a [String],
    pub sigils: &'a [char],
    pub destinations: Destinations,
    /// SVG images are replaced by their text.
    pub hides_svg: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub source: String,
    pub alt: String,
    pub title: Option<String>,
    range: Range<usize>,
}

/// What is known about an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageState<'a> {
    /// It can be shown from its own address, if that isn't a file, or from another one.
    Ready(Option<&'a str>),
    Pending,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Edit {
    range: Range<usize>,
    text: String,
}

/// A text that only waits for its images.
#[derive(Clone, Debug)]
pub struct Prepared {
    source: String,
    edits: Vec<Edit>,
    pub images: Vec<Image>,
    pub links: Recognition,
}

pub fn prepare(source: &str, options: Options) -> Prepared {
    let Adapted { source, math } = adapt(&normalize(source));
    let is_https_only = options.destinations == Destinations::Https;
    let code = if is_https_only {
        HashSet::new()
    } else {
        linked_code(&source, options)
    };
    let finder = Finder {
        is_https_only,
        sigils: options.sigils.to_vec(),
    };
    let mut editor = Editor {
        source: &source,
        math: &math,
        options,
        edits: Vec::new(),
        images: Vec::new(),
        split: HashSet::new(),
    };
    if editor.is_needed() {
        editor.edit();
    }
    let Editor { edits, images, .. } = editor;
    Prepared {
        edits,
        images,
        links: Recognition { finder, code },
        source,
    }
}

impl Prepared {
    pub fn render<'a>(&self, state: impl Fn(&str) -> ImageState<'a>) -> String {
        let images = self.images.iter().filter_map(|image| {
            let url = match state(&image.source) {
                ImageState::Ready(_) if is_web_address(&image.source) => return None,
                ImageState::Ready(url) => url.filter(|url| !url.is_empty()),
                ImageState::Pending => Some(PENDING_IMAGE),
                ImageState::Unavailable => None,
            };
            let text = match url {
                Some(url) => {
                    let title = image.title.iter().filter(|title| !title.is_empty());
                    let title: String = title.map(|title| format!(" {}", quoted(title))).collect();
                    format!("![{}](<{url}>{title})", escape_label(&image.alt))
                }
                None => escape(&image.alt),
            };
            Some(Edit {
                range: image.range.clone(),
                text,
            })
        });
        let mut edits: Vec<_> = self.edits.iter().cloned().chain(images).collect();
        edits.sort_by_key(|edit| std::cmp::Reverse(edit.range.start));
        apply(&edits, self.source.clone())
    }
}

/// Applies edits from the last one to the first.
///
/// The original takes the places of an edit from the text before all edits, also if the edit before it has moved what
/// is there. So if an image is alone on its line and the text after it has a reference such as `&lt;`, the end of
/// that text is there twice.
fn apply(edits: &[Edit], mut text: String) -> String {
    for (index, edit) in edits.iter().enumerate() {
        let mut end = edit.range.end;
        let mut moved = 0;
        for last in edits[..index]
            .iter()
            .rev()
            .take_while(|last| last.range.start < edit.range.end)
        {
            let units = |text: &str| text.encode_utf16().count() as isize;
            moved += units(&last.text) - last.range.len() as isize;
            end = (end + last.text.len()).saturating_sub(last.range.len());
        }
        end = end.min(text.len());
        for c in text[..end].chars().rev() {
            if moved <= 0 {
                break;
            }
            moved -= c.len_utf16() as isize;
            end -= c.len_utf8();
        }
        text.replace_range(edit.range.start..end.max(edit.range.start), &edit.text);
    }
    text
}

fn is_web_address(url: &str) -> bool {
    ["http:", "https:", "data:", "blob:"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// Puts a backslash before everything that could be a mark.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// A title in quotes, as in JSON.
fn quoted(text: &str) -> String {
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            '\u{8}' => quoted.push_str("\\b"),
            '\u{c}' => quoted.push_str("\\f"),
            '\0'..='\u{1f}' => quoted.push_str(&format!("\\u{:04x}", c as u32)),
            _ => quoted.push(c),
        }
    }
    quoted + "\""
}

/// Code in the text that names a file or a command. It looks between marks of the same length and doesn't read the
/// text, so it also finds pieces that are no code. They do no harm.
fn linked_code(source: &str, options: Options) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut ends: HashMap<usize, usize> = HashMap::new();
    let mut from = 0;
    while let Some(start) = source[from..].find('`').map(|index| from + index) {
        from = crate::characters::run_end(source, start);
        let Some(previous) = ends.insert(from - start, from) else {
            continue;
        };
        let code = source[previous..start]
            .replace("\r\n", " ")
            .replace(['\r', '\n'], " ");
        let inner = code
            .strip_prefix(' ')
            .and_then(|code| code.strip_suffix(' '));
        let code = inner
            .filter(|code| code.contains(|c| c != ' '))
            .unwrap_or(&code);
        let link = classify(
            code,
            Context {
                workspace: options.workspace,
                ..Context::default()
            },
        );
        let is_command = || {
            code.strip_prefix('/')
                .is_some_and(|name| options.commands.iter().any(|command| command == name))
        };
        if matches!(link, Some(Link::File(_) | Link::MaybeFile(_))) || is_command() {
            found.insert(code.to_owned());
        }
    }
    found
}

/// Whether a line is the one under a table's header, or close to it.
fn is_like_separator(line: &str) -> bool {
    let line = line.split(['\u{2028}', '\u{2029}']).next().unwrap_or(line);
    let rest = line.trim_start_matches(['\t', ' ', '>', '|']);
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    line.contains('|')
        && rest.starts_with('-')
        && rest.bytes().all(|byte| b"-\t :|".contains(&byte))
}

/// Whether a table with a line before it could be in the text.
fn may_have_late_table(source: &str) -> bool {
    let mut lines = source
        .split('\n')
        .flat_map(|line| line.strip_suffix('\r').unwrap_or(line).split('\r'));
    let (Some(mut first), Some(mut second)) = (lines.next(), lines.next()) else {
        return false;
    };
    lines.any(|third| {
        let has_text = first.contains(|c| !matches!(c, '\t' | ' ' | '>'));
        let is_table = has_text && !second.is_empty() && is_like_separator(third);
        (first, second) = (second, third);
        is_table
    })
}

/// Whether there is something like `<https:` in the text.
fn has_autolink(source: &str) -> bool {
    source.split('<').skip(1).any(|rest| {
        let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        letters > 0 && at(rest, letters) == Some(b':')
    })
}

struct Editor<'a> {
    source: &'a str,
    math: &'a [Range<usize>],
    options: Options<'a>,
    edits: Vec<Edit>,
    images: Vec<Image>,
    /// The ends of lines that already end a paragraph.
    split: HashSet<usize>,
}

/// What definitions say, by their labels.
type Definitions<'t> = HashMap<&'t str, &'t Target>;

impl Editor<'_> {
    /// Whether there can be something to change. Reading the text takes time, and this happens for each new word.
    fn is_needed(&self) -> bool {
        let source = self.source;
        source.contains("![")
            || source.contains("||")
            || source.contains('&')
            || may_have_late_table(source)
            || match self.options.destinations {
                Destinations::Https => source.contains(']') || has_autolink(source),
                Destinations::Workspace => self.options.workspace.is_some_and(|workspace| {
                    !workspace.is_empty()
                        && source.contains("](")
                        && (source.contains(&format!("{workspace}/")) || source.contains('\\'))
                }),
            }
    }

    fn edit(&mut self) {
        let tree = outline(
            self.source,
            Extensions {
                html: true,
                tables: true,
            },
        );
        let mut definitions = Definitions::new();
        for node in tree.walk(Tree::ROOT) {
            if let Kind::Definition { label, target } = &tree.get(node).kind {
                definitions.entry(label).or_insert(target);
            }
        }
        // A node, the one before it, and whether it is in the cell of a table.
        let mut next: Vec<(NodeId, Option<NodeId>, bool)> = vec![(Tree::ROOT, None, false)];
        while let Some((id, previous, is_in_cell)) = next.pop() {
            let node = tree.get(id);
            let is_math = is_in(self.math, node.range.start);
            match &node.kind {
                Kind::Paragraph => self.split_images(&tree, id),
                Kind::Table => self.start_table(node, previous.map(|previous| tree.get(previous))),
                Kind::TableRow => self.keep_empty_cells(node),
                Kind::Text(_) => self.decode_text(node, is_in_cell),
                Kind::Image { alt, target } => {
                    if !is_math {
                        self.add_image(node, alt, Some(target));
                    }
                    continue;
                }
                Kind::ImageReference { alt, label } => {
                    if !is_math {
                        self.add_image(node, alt, definitions.get(label.as_str()).copied());
                    }
                    continue;
                }
                Kind::Link(target) if !is_math => match self.options.destinations {
                    Destinations::Https => self.drop_unsafe_link(&tree, node, Some(target)),
                    Destinations::Workspace => self.add_title(node, target),
                },
                Kind::LinkReference { label }
                    if !is_math && self.options.destinations == Destinations::Https =>
                {
                    self.drop_unsafe_link(&tree, node, definitions.get(label.as_str()).copied());
                }
                _ => {}
            }
            let is_in_cell = is_in_cell || node.kind == Kind::TableCell;
            for (index, &child) in node.children.iter().enumerate().rev() {
                next.push((
                    child,
                    index.checked_sub(1).map(|index| node.children[index]),
                    is_in_cell,
                ));
            }
        }
    }

    fn replace(&mut self, range: Range<usize>, text: impl Into<String>) {
        self.edits.push(Edit {
            range,
            text: text.into(),
        });
    }

    fn line_start(&self, place: usize) -> usize {
        // The original also looks at the place itself if it is the first.
        self.source[..place].rfind('\n').map_or(0, |end| end + 1)
    }

    fn add_image(&mut self, node: &Node, alt: &str, target: Option<&Target>) {
        let is_hidden = match self.options.destinations {
            Destinations::Https => target.is_none_or(|target| https_only(&target.url).is_none()),
            Destinations::Workspace => false,
        };
        if is_hidden || self.options.hides_svg && target.is_some_and(|target| is_svg(&target.url)) {
            self.replace(node.range.clone(), escape(alt));
        } else if let Some(Target { url, title }) = target {
            let image = Image {
                source: url.clone(),
                alt: alt.to_owned(),
                title: title.clone(),
                range: node.range.clone(),
            };
            self.images.push(image);
        }
    }

    /// An image that is alone on its line becomes a paragraph, because the reader shows only such images as blocks.
    fn split_images(&mut self, tree: &Tree, paragraph: NodeId) {
        let source = self.source;
        let children = tree.children(paragraph);
        let paragraph = tree.get(paragraph);
        for child in children.filter(|child| is_image(tree, child)) {
            let Range { start, end } = child.range;
            let line_start = self.line_start(start);
            let line_end = source[end..]
                .find('\n')
                .map_or(source.len(), |length| end + length);
            let prefix = &source[line_start..start];
            let suffix = source[end..line_end].trim_start_matches(is_space);
            let is_first =
                start == paragraph.range.start || prefix.chars().all(|c| c == '>' || is_space(c));
            if !is_first || !matches!(suffix, "" | "\\") {
                continue;
            }
            let quotes = only_quotes(prefix);
            let before = (line_start > paragraph.range.start).then(|| line_start - 1);
            let after = (line_end < paragraph.range.end).then_some(line_end);
            for boundary in before.into_iter().chain(after) {
                if self.split.insert(boundary) {
                    // At the end of a paragraph, the backslash of a line break would be shown.
                    let is_break = source[..boundary].ends_with('\\');
                    self.replace(
                        boundary - usize::from(is_break)..boundary + 1,
                        format!("\n{quotes}\n"),
                    );
                }
            }
        }
    }

    /// The reader finds a table only at the start of a paragraph.
    fn start_table(&mut self, table: &Node, previous: Option<&Node>) {
        let is_late = previous.is_some_and(|node| {
            node.kind == Kind::Paragraph && node.last_line + 1 == table.first_line
        });
        if !is_late {
            return;
        }
        let start = table.range.start;
        let line_start = self.source[..start]
            .rfind(['\n', '\r'])
            .map_or(0, |end| end + 1);
        let line_end = self.source[..line_start]
            .trim_end_matches(['\n', '\r'])
            .len()
            .max(line_start.saturating_sub(2));
        let newline = &self.source[line_end..line_start];
        let quotes = only_quotes(&self.source[line_start..start]);
        self.replace(line_end..line_start, format!("{newline}{quotes}{newline}"));
    }

    /// The reader takes `||` for a spoiler, so an empty cell needs a space.
    fn keep_empty_cells(&mut self, row: &Node) {
        let bytes = &self.source.as_bytes()[row.range.clone()];
        for index in 1..bytes.len() {
            let is_empty =
                bytes[index - 1..=index] == *b"||" && (index < 2 || bytes[index - 2] != b'\\');
            let place = row.range.start + index;
            if is_empty && !is_in(self.math, place - 1) {
                self.replace(place..place, " ");
            }
        }
    }

    /// Replaces references such as `&lt;`, and keeps `||` from being a spoiler.
    fn decode_text(&mut self, node: &Node, is_in_cell: bool) {
        let text = &self.source[node.range.clone()];
        let mut out = String::new();
        let mut done = 0;
        let mut index = 0;
        while let Some(found) = text[index..].find(['&', '|']).map(|found| index + found) {
            index = found + 1;
            let is_escaped = text[..found].ends_with('\\');
            let end = if text[found..].starts_with("||") {
                found + 2
            } else {
                references_end(text, found)
            };
            if is_escaped || end == found {
                continue;
            }
            index = end;
            if is_in(self.math, node.range.start + found) {
                continue;
            }
            out.push_str(&text[done..found]);
            done = end;
            if text[found..].starts_with('|') {
                out.push_str("\\|\\|");
                continue;
            }
            let decoded = escape(&decode(&text[found..end]));
            if is_in_cell {
                out.push_str(
                    &decoded
                        .replace("\r\n", "\n")
                        .replace(['\r', '\n'], CELL_BREAK),
                );
            } else {
                out.push_str(&decoded);
            }
        }
        out.push_str(&text[done..]);
        if out != text {
            self.replace(node.range.clone(), out);
        }
    }

    /// A link that may not be opened keeps only its text.
    fn drop_unsafe_link(&mut self, tree: &Tree, link: &Node, target: Option<&Target>) {
        if target.is_some_and(|target| https_only(&target.url).is_some()) {
            return;
        }
        let (Some(&first), Some(&last)) = (link.children.first(), link.children.last()) else {
            return self.replace(link.range.clone(), "");
        };
        self.replace(link.range.start..tree.get(first).range.start, "");
        self.replace(tree.get(last).range.end..link.range.end, "");
    }

    /// A link to a file of the workspace shows its path there when the mouse is over it.
    fn add_title(&mut self, link: &Node, target: &Target) {
        let path = self
            .options
            .workspace
            .filter(|workspace| !workspace.is_empty())
            .and_then(|workspace| target.url.strip_prefix(workspace)?.strip_prefix('/'));
        let has_title =
            target.title.is_some() || ends_with_empty_title(&self.source[link.range.clone()]);
        if let Some(path) = path.filter(|_| !has_title) {
            let end = link.range.end - 1;
            self.replace(end..end, format!(" {}", quoted(path)));
        }
    }
}

/// Whether it is an image, or a link with only an image in it.
fn is_image(tree: &Tree, node: &Node) -> bool {
    match node.kind {
        Kind::Image { .. } | Kind::ImageReference { .. } => true,
        Kind::Link(_) | Kind::LinkReference { .. } => {
            matches!(node.children[..], [child] if is_image(tree, tree.get(child)))
        }
        _ => false,
    }
}

fn is_svg(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    url.starts_with("data:image/svg+xml")
        || url.ends_with(".svg")
        || url.contains(".svg?")
        || url.contains(".svg#")
}

/// The marks of quotes before a text, with spaces for everything else.
fn only_quotes(prefix: &str) -> String {
    let marks: String = prefix
        .chars()
        .map(|c| if c == '>' { '>' } else { ' ' })
        .collect();
    marks.trim_end().to_owned()
}

/// Where the references end that follow each other from a place on.
fn references_end(text: &str, start: usize) -> usize {
    let mut end = start;
    while text[end..].starts_with('&') {
        let Some(length) = text[end..].find(';') else {
            break;
        };
        let name = &text[end + 1..end + length];
        let is_reference = match name.strip_prefix('#') {
            Some(number) => {
                let is_decimal =
                    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
                is_decimal
                    || number.strip_prefix(['x', 'X']).is_some_and(|digits| {
                        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
            }
            None => {
                name.len() >= 2
                    && name.as_bytes()[0].is_ascii_alphabetic()
                    && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
            }
        };
        if !is_reference {
            break;
        }
        end += length + 1;
    }
    end
}

/// Whether a link has `""`, `''` or `()` as its title.
fn ends_with_empty_title(link: &str) -> bool {
    let Some(inner) = link.strip_suffix(')') else {
        return false;
    };
    let inner = inner.trim_end_matches(is_space);
    ["\"\"", "''", "()"].iter().any(|title| {
        inner
            .strip_suffix(title)
            .is_some_and(|before| before.ends_with(is_space))
    })
}
