//! Diffs, after CodeMirror's `diff` mode.

use crate::stream::{Kind, Line, Mode};

#[derive(Default)]
pub struct Diff;

impl Mode for Diff {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        let first = line
            .text
            .first()
            .copied()
            .map(u32::from)
            .and_then(char::from_u32);
        let kind = match first {
            Some('+') => Some(Kind::Inserted),
            Some('-') => Some(Kind::Deleted),
            Some('@') => Some(Kind::Meta),
            _ => None,
        };
        // Spaces at the end of a line are a token of their own, but Paseo gives them the same color.
        line.skip_to_end();
        kind
    }
}
