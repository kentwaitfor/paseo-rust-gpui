//! Properties and INI files, after CodeMirror's `properties` mode.

use crate::stream::{Kind, Line, Mode};

#[derive(Default)]
pub struct Properties {
    position: Position,
    /// Whether the value goes on in the next line.
    goes_on: bool,
    is_after_section: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Position {
    #[default]
    Name,
    Value,
    Comment,
}

impl Mode for Properties {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        let is_first = line.is_at_start() || self.is_after_section;
        self.is_after_section = false;
        if is_first {
            if !self.goes_on {
                self.position = Position::Name;
            }
            self.goes_on = false;
            line.eat_space();
        }
        match line.next() {
            Some('#' | '!' | ';') if is_first => {
                self.position = Position::Comment;
                line.skip_to_end();
            }
            Some('[') if is_first => {
                self.is_after_section = true;
                line.skip_to(']');
                line.eat(']');
                return Some(Kind::Header);
            }
            Some('=' | ':') => {
                self.position = Position::Value;
                return None;
            }
            Some('\\') if self.position == Position::Value => {
                self.goes_on |= line.is_at_end();
            }
            _ => {}
        }
        match self.position {
            Position::Name => Some(Kind::Definition),
            Position::Value => Some(Kind::Quote),
            Position::Comment => Some(Kind::Comment),
        }
    }
}
