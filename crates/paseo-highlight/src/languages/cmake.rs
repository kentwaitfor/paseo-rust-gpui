//! CMake, after CodeMirror's `cmake` mode.

use crate::stream::{Kind, Line, Mode, is_word, regex};

#[derive(Default)]
pub struct CMake {
    /// The quote that ends the string, if it goes on.
    string: Option<char>,
}

impl Mode for CMake {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        let c = line.next()?;
        if c == '$' {
            let is_name = line.eat_pattern(regex!("({)?[a-zA-Z0-9_]+(})?"));
            return Some(if is_name {
                Kind::SpecialVariable
            } else {
                Kind::Variable
            });
        }
        if let Some(quote) = self.string {
            line.back_up(1);
            return self.string(line, quote);
        }
        if line.eat_pattern(regex!(r"(\s+)?\w+\(")) || line.eat_pattern(regex!(r"(\s+)?\w+\ \(")) {
            line.back_up(1);
            return Some(Kind::Definition);
        }
        match c {
            '#' => {
                line.skip_to_end();
                Some(Kind::Comment)
            }
            '\'' | '"' => self.string(line, c),
            '(' | ')' => Some(Kind::Bracket),
            '0'..='9' => Some(Kind::Number),
            _ => {
                line.eat_while(|c| is_word(c) || c == '-');
                None
            }
        }
    }
}

impl CMake {
    fn string(&mut self, line: &mut Line, quote: char) -> Option<Kind> {
        self.string = Some(quote);
        let mut before = None;
        while let Some(c) = line.next() {
            if c == quote {
                self.string = None;
                break;
            }
            if c == '$' && before != Some('\\') && quote == '"' {
                line.back_up(1);
                break;
            }
            before = Some(c);
        }
        Some(Kind::String)
    }
}
