//! What kind of diagram a source is, as far as it matters here.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Flowchart,
    State,
    Class,
    Entities,
    Mindmap,
    Gantt,
    Other,
}

impl Kind {
    pub fn of(source: &str) -> Self {
        let mut lines = source
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty());
        let mut first = lines.next();
        // Settings may come before it.
        if first == Some("---") {
            first = lines.by_ref().skip_while(|line| *line != "---").nth(1);
        }
        while first.is_some_and(|line| line.starts_with("%%")) {
            let is_open = |line: &str| line.starts_with("%%{") && !line.ends_with("}%%");
            if first.is_some_and(is_open) {
                lines.by_ref().find(|line| line.ends_with("}%%"));
            }
            first = lines.next();
        }
        let is_name = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
        let first = first.unwrap_or_default();
        let end = first.find(|letter| !is_name(letter)).unwrap_or(first.len());
        match &first[..end] {
            "flowchart" | "flowchart-elk" | "graph" => Self::Flowchart,
            "stateDiagram" | "stateDiagram-v2" => Self::State,
            "classDiagram" | "classDiagram-v2" => Self::Class,
            "erDiagram" => Self::Entities,
            "mindmap" => Self::Mindmap,
            "gantt" => Self::Gantt,
            _ => Self::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_named_in_the_first_line_that_counts() {
        for (source, kind) in [
            ("graph TD; A-->B", Kind::Flowchart),
            ("\n  flowchart LR\n A", Kind::Flowchart),
            ("%% a note\ngantt\n", Kind::Gantt),
            ("%%{init: {}}%%\nmindmap", Kind::Mindmap),
            ("%%{init: {\n}\n}%%\nstateDiagram-v2", Kind::State),
            ("---\ntitle: gantt\n---\nclassDiagram", Kind::Class),
            ("sequenceDiagram\n", Kind::Other),
            ("", Kind::Other),
            ("---", Kind::Other),
        ] {
            assert_eq!(Kind::of(source), kind, "{source}");
        }
    }
}
