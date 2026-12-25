//! Keeps the colors in their places while somebody types, until they are found anew.

use paseo_content::source::Text;
use paseo_content::source::buffer::{Change, Step};

/// How long each piece of a line is, and what it is.
type Pieces<T> = Vec<(usize, T)>;

/// What is added gets the color of what it is added to.
pub(super) fn follow<T: Clone + Default + PartialEq>(colors: &mut Vec<Pieces<T>>, step: &Step) {
    let lines = step.lines();
    // They come later than the text.
    if colors.len() < lines.before {
        return;
    }
    let (before, after) = (&step.before, &step.after);
    let first = before.range(lines.first).start;
    let mut runs: Pieces<T> = Vec::new();
    let old = colors[lines.first..lines.before].iter();
    for (line, pieces) in (lines.first..).zip(old) {
        let mut left = before.range(line).len();
        for (length, kind) in pieces {
            let length = left.min(*length);
            left -= length;
            runs.push((length, kind.clone()));
        }
        // Also the break, and what has no color.
        runs.push((
            before.next_start(line) - before.range(line).end + left,
            T::default(),
        ));
    }
    let mut start = first;
    let runs = runs.into_iter().map(|(length, kind)| {
        let range = start..start + length;
        start = range.end;
        (grown(&range, &step.changes), kind)
    });
    let runs: Vec<_> = runs.collect();
    let new = (lines.first..lines.after).map(|line| of_line(after, line, first, &runs));
    let new: Vec<_> = new.collect();
    colors.splice(lines.first..lines.before, new);
}

/// How long a piece is after the changes. What is added at its start belongs to the piece before it.
fn grown(range: &std::ops::Range<usize>, changes: &[Change]) -> usize {
    let mut length = range.len();
    for change in changes {
        let removed = change.range.end.min(range.end);
        length -= removed.saturating_sub(change.range.start.max(range.start));
        let is_here = range.start < change.range.start && change.range.start <= range.end
            || range.start == 0 && change.range.start == 0 && !range.is_empty();
        if is_here {
            length += change.added.len();
        }
    }
    length
}

fn of_line<T: Clone>(text: &Text, line: usize, first: usize, runs: &[(usize, T)]) -> Pieces<T> {
    let range = text.range(line);
    let mut start = first;
    let pieces = runs.iter().filter_map(|(length, kind)| {
        let run = start..start + length;
        start = run.end;
        let from = run.start.max(range.start);
        let length = run.end.min(range.end).saturating_sub(from);
        (length > 0).then(|| (length, kind.clone()))
    });
    pieces.collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use paseo_content::source::buffer::{Buffer, Edit, Kind, Selection};

    use super::*;

    fn after(changes: Vec<Change>) -> Vec<Pieces<u8>> {
        let mut colors = vec![vec![(3, 1), (1, 0), (2, 2)], vec![(4, 3)], vec![(1, 4)]];
        let mut buffer = Buffer::new(Arc::new(Text::new("let xy\nmore\n!".into())));
        let edit = Edit {
            changes,
            selection: Selection::default(),
            kind: Kind::Other,
        };
        buffer.edit(edit, Duration::ZERO);
        for step in buffer.take_steps() {
            follow(&mut colors, &step);
        }
        colors
    }

    #[test]
    fn colors_stay_with_their_letters() {
        let change = |range, text: &str| vec![Change::new(range, text)];
        assert_eq!(after(change(3..3, "s"))[0], [(4, 1), (1, 0), (2, 2)]);
        assert_eq!(after(change(6..6, "z"))[0], [(3, 1), (1, 0), (3, 2)]);
        assert_eq!(after(change(1..5, ""))[0], [(1, 1), (1, 2)]);
        let split = after(change(5..5, "\n"));
        assert_eq!(split.len(), 4);
        assert_eq!(
            (&split[0], &split[1]),
            (&vec![(3, 1), (1, 0), (1, 2)], &vec![(1, 2)])
        );
        let joined = after(change(6..7, ""));
        assert_eq!(joined, [vec![(3, 1), (1, 0), (2, 2), (4, 3)], vec![(1, 4)]]);
        let indented = after(vec![Change::new(0..0, "  "), Change::new(7..7, "  ")]);
        assert_eq!(indented[2], [(1, 4)]);
        assert_eq!(
            indented[0].iter().map(|(length, _)| length).sum::<usize>(),
            8
        );
    }
}
