//! Mermaid draws `<i>` in the labels of boxes as italics, and merman as text. So these tags go
//! through merman as letters without a width, and become italics in the SVG.

use std::borrow::Cow;

use crate::kind::Kind;

/// Nothing uses these letters, because each program may give them a meaning of its own.
const START: char = '\u{e0f0}';
const END: char = '\u{e0f1}';
const LEANING: &str = "<tspan font-style=\"italic\">";
const LEANING_END: &str = "</tspan>";

pub(crate) fn unmarked(text: &str) -> Cow<'_, str> {
    if text.contains([START, END]) {
        text.replace([START, END], "").into()
    } else {
        text.into()
    }
}

/// Mermaid itself leaves the tags in the labels of lines and messages as they are.
pub(crate) fn mark(source: &str, kind: Kind) -> Cow<'_, str> {
    let has_brackets = match kind {
        Kind::Flowchart | Kind::Class => true,
        Kind::State | Kind::Mindmap => false,
        Kind::Entities | Kind::Gantt | Kind::Other => return source.into(),
    };
    if !source.contains("<i") && !source.contains("<I") {
        return source.into();
    }
    let mut marked = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        let mut depth = if has_brackets { 0 } else { 1 };
        // A state's line to another one has a label of its own.
        let is_of_line = !has_brackets && line.contains("-->");
        let mut is_between_bars = false;
        let mut rest = line;
        while let Some(letter) = rest.chars().next() {
            let is_label = depth > 0 && !is_between_bars && !is_of_line;
            if is_label && let Some((mark, length)) = tag(rest) {
                marked.push(mark);
                rest = &rest[length..];
                continue;
            }
            match letter {
                '[' | '(' | '{' => depth += 1,
                ']' | ')' | '}' => depth = (depth - 1).max(0),
                '|' if depth == 0 => is_between_bars = !is_between_bars,
                _ => {}
            }
            marked.push(letter);
            rest = &rest[letter.len_utf8()..];
        }
    }
    marked.into()
}

/// Which mark a text starts with, and how long its tag is.
fn tag(text: &str) -> Option<(char, usize)> {
    let rest = text.strip_prefix('<')?;
    let (mark, rest) = match rest.strip_prefix('/') {
        Some(rest) => (END, rest),
        None => (START, rest),
    };
    let rest = rest.strip_prefix(['i', 'I'])?.trim_start();
    let rest = rest.strip_prefix('>')?;
    Some((mark, text.len() - rest.len()))
}

/// Makes italics of what is between the marks. They may be in different elements.
pub(crate) fn lean(svg: &str) -> Cow<'_, str> {
    if !svg.contains([START, END]) {
        return svg.into();
    }
    let mut leaning = String::with_capacity(svg.len());
    let mut is_leaning = false;
    let mut rest = svg;
    while !rest.is_empty() {
        let (text, after) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
        lean_text(text, &mut is_leaning, &mut leaning);
        let end = after.find('>').map_or(after.len(), |end| end + 1);
        let (tag, after) = after.split_at(end);
        leaning.push_str(&unmarked(tag));
        rest = after;
    }
    leaning.into()
}

fn lean_text(text: &str, is_leaning: &mut bool, leaning: &mut String) {
    let parts = text.split_inclusive([START, END]);
    for part in parts {
        let said = unmarked(part);
        if *is_leaning && !said.trim().is_empty() {
            leaning.extend([LEANING, &said, LEANING_END]);
        } else {
            leaning.push_str(&said);
        }
        match part.chars().next_back() {
            Some(START) => *is_leaning = true,
            Some(END) => *is_leaning = false,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(source: &str, kind: Kind) -> String {
        mark(source, kind).replace(START, "«").replace(END, "»")
    }

    #[test]
    fn only_labels_of_boxes_are_marked() {
        let of = |source| marked(source, Kind::Flowchart);
        assert_eq!(of("A[\"<i>a</i> b\"]"), "A[\"«a» b\"]");
        assert_eq!(of("A -->|<i>a</i>| B(<I >b</i>)"), "A -->|<i>a</i>| B(«b»)");
        assert_eq!(of("A -- <i>a</i> --> B"), "A -- <i>a</i> --> B");
        assert_eq!(marked("A : <i>a</i>", Kind::State), "A : «a»");
        assert_eq!(
            marked("A --> B : <i>a</i>", Kind::State),
            "A --> B : <i>a</i>"
        );
        assert_eq!(marked("  <i>a</i>", Kind::Mindmap), "  «a»");
        assert_eq!(marked("A->>B: <i>a</i>", Kind::Other), "A->>B: <i>a</i>");
    }

    #[test]
    fn what_is_marked_leans_in_all_elements() {
        let svg = format!("<text>a {START}b</text><text> </text><text>c{END} d</text>");
        let leaning = "<text>a <tspan font-style=\"italic\">b</tspan></text><text> </text>\
            <text><tspan font-style=\"italic\">c</tspan> d</text>";
        assert_eq!(lean(&svg), leaning);
        assert_eq!(lean("<text>a</text>"), "<text>a</text>");
    }
}
