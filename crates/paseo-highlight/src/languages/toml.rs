//! TOML, after CodeMirror's `toml` mode.

use crate::stream::{Kind, Line, Mode, regex};

pub struct Toml {
    /// The quotes that end the string.
    string: Option<&'static str>,
    is_key: bool,
    arrays: usize,
}

impl Default for Toml {
    fn default() -> Self {
        Self {
            string: None,
            is_key: true,
            arrays: 0,
        }
    }
}

impl Mode for Toml {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        if self.string.is_none() {
            let quotes = ["'''", "\"\"\"", "'", "\""];
            self.string = quotes.into_iter().find(|quotes| line.eat_text(quotes));
        }
        if let Some(quotes) = self.string {
            return self.string(line, quotes);
        }
        if line.is_at_start() && self.arrays == 0 {
            self.is_key = true;
        }
        let next = line.peek();
        if self.arrays > 0 && next == Some(']') {
            line.next();
            self.arrays -= 1;
            return Some(Kind::Bracket);
        }
        if self.is_key && next == Some('[') && line.skip_to(']') {
            line.next();
            line.eat(']');
            return Some(Kind::Atom);
        }
        if next == Some('#') {
            line.skip_to_end();
            return Some(Kind::Comment);
        }
        if line.eat_space() {
            return None;
        }
        if self.is_key {
            if line.eat_while(|c| c != '=' && c != ' ') {
                return Some(Kind::Property);
            }
            line.next();
            self.is_key = false;
            return None;
        }
        if line.eat_pattern(regex!(r"^\d\d\d\d[\d\-\:\.T]*Z"))
            || line.eat_text("true")
            || line.eat_text("false")
        {
            return Some(Kind::Atom);
        }
        if next == Some('[') {
            self.arrays += 1;
            line.next();
            return Some(Kind::Bracket);
        }
        if line.eat_pattern(regex!(r"^\-?\d+(?:\.\d+)?")) {
            return Some(Kind::Number);
        }
        line.next();
        None
    }
}

impl Toml {
    fn string(&mut self, line: &mut Line, quotes: &str) -> Option<Kind> {
        while !line.is_at_end() {
            if line.eat_text(quotes) {
                self.string = None;
                break;
            }
            let is_escape = line.next() == Some('\\');
            if is_escape {
                line.next();
            } else {
                // The original never comes back if a carriage return is the first character here.
                line.eat_while(|c| !matches!(c, '\\' | '"' | '\''));
            }
        }
        Some(if self.is_key {
            Kind::Property
        } else {
            Kind::String
        })
    }
}
