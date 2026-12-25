//! Changes in the form that `diff` and Git write.

use super::{Kind, Line, lines};

/// Reads the lines of a change. What Git says about the files is left out, but not where each of several files starts.
pub fn parse(text: &str) -> Vec<Line> {
    let lines = lines(text);
    let is_file = |line: &&String| line.starts_with("diff --git ");
    let has_several_files = lines.iter().filter(is_file).count() > 1;
    let kind = |line: &String| {
        let starts = |sign: &str| line.starts_with(sign);
        if starts("@@") || starts("\\ No newline") || has_several_files && is_file(&line) {
            Some(Kind::Header)
        } else if ["+++", "---", "diff --git", "index "]
            .into_iter()
            .any(starts)
        {
            None
        } else if starts("+") {
            Some(Kind::Added)
        } else if starts("-") {
            Some(Kind::Removed)
        } else {
            Some(Kind::Context)
        }
    };
    lines
        .into_iter()
        .filter_map(|line| Some(Line::new(kind(&line)?, line)))
        .collect()
}
