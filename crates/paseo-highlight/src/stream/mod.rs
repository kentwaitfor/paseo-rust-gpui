//! Reads code line by line, as the older languages of CodeMirror do.

use std::rc::Rc;

mod line;
pub mod pattern;

pub use line::{Line, is_digit, is_space, is_word};
pub use pattern::Pattern;
pub(crate) use pattern::regex;

/// A set of words, from a text with spaces between them.
macro_rules! words {
    ($words:literal) => {{
        static WORDS: std::sync::OnceLock<std::collections::HashSet<&'static str>> =
            std::sync::OnceLock::new();
        WORDS.get_or_init(|| $words.split_ascii_whitespace().collect())
    }};
}
pub(crate) use words;

use crate::Style;

/// What these languages call the parts of code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Atom,
    Attribute,
    Bracket,
    Builtin,
    Character,
    Comment,
    Definition,
    Deleted,
    Header,
    Inserted,
    Invalid,
    Keyword,
    MacroName,
    Meta,
    Number,
    Operator,
    Property,
    Punctuation,
    Quote,
    SpecialString,
    SpecialVariable,
    String,
    Tag,
    Type,
    Variable,
}

impl Kind {
    /// Some parts have a name, but no color.
    pub fn style(self) -> Option<Style> {
        Some(match self {
            Kind::Atom | Kind::Keyword => Style::Keyword,
            Kind::Attribute => Style::Attribute,
            Kind::Bracket | Kind::Punctuation => Style::Punctuation,
            Kind::Builtin | Kind::SpecialVariable | Kind::Variable => Style::Variable,
            Kind::Character | Kind::SpecialString | Kind::String => Style::String,
            Kind::Comment => Style::Comment,
            Kind::Definition => Style::Definition,
            Kind::Deleted => Style::DiffDeletion,
            Kind::Header => Style::Heading,
            Kind::Inserted => Style::DiffAddition,
            Kind::Meta => Style::Meta,
            Kind::Number => Style::Number,
            Kind::Operator => Style::Operator,
            Kind::Property => Style::Property,
            Kind::Tag => Style::Tag,
            Kind::Type => Style::Type,
            Kind::Invalid | Kind::MacroName | Kind::Quote => return None,
        })
    }
}

/// A language, and what it remembers from one token to the next.
pub trait Mode: Default {
    /// Reads the next token of a line that is not at its end. If it does not go on in the line, it is asked again.
    fn token(&mut self, line: &mut Line) -> Option<Kind>;

    fn blank_line(&mut self) {}
}

/// Parts of the code and what they are, in order.
pub type Tokens = Vec<(std::ops::Range<usize>, Kind)>;

/// How much is read at once.
const CHUNK: usize = 512;
/// The rest of a longer line gets no colors.
const MAX_LINE: usize = 10_000;
/// How often a language may be asked for a token without going on.
const MAX_TRIES: usize = 10;

/// Reads a text in one language.
pub struct Reader<M> {
    mode: M,
    code: Rc<[u16]>,
    pos: usize,
    end: usize,
    tokens: Tokens,
}

impl<M: Mode> Reader<M> {
    pub fn new(code: Rc<[u16]>) -> Self {
        Self {
            mode: M::default(),
            pos: 0,
            end: code.len(),
            code,
            tokens: Vec::new(),
        }
    }

    /// Reads some more lines. Returns the tokens at the end.
    pub fn advance(&mut self) -> Option<Tokens> {
        let end = self.end.min(self.pos + CHUNK);
        while self.pos < end {
            self.read_line();
        }
        (self.pos >= self.end).then(|| std::mem::take(&mut self.tokens))
    }

    pub fn stop_at(&mut self, pos: usize) {
        self.end = self.end.min(pos);
    }

    fn read_line(&mut self) {
        let rest = &self.code[self.pos..];
        let length = rest.iter().position(|unit| *unit == u16::from(b'\n'));
        let mut line = Line::new(&rest[..length.unwrap_or(rest.len())]);
        if line.is_at_end() {
            self.mode.blank_line();
        }
        while !line.is_at_end() {
            line.start = line.pos;
            let mut kind = None;
            let mut tries = 0;
            while line.pos <= line.start {
                if tries == MAX_TRIES {
                    // The original fails here too, and then the code has no colors.
                    self.tokens.clear();
                    self.pos = self.end;
                    return;
                }
                kind = self.mode.token(&mut line);
                tries += 1;
            }
            if let Some(kind) = kind {
                let range = self.pos + line.start..self.pos + line.pos;
                self.tokens.push((range, kind));
            }
            if line.start > MAX_LINE {
                break;
            }
        }
        self.pos += line.text.len() + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Line, Mode, Reader};

    /// Stops at the first `x`.
    #[derive(Default)]
    struct Stuck;

    impl Mode for Stuck {
        fn token(&mut self, line: &mut Line) -> Option<Kind> {
            line.eat_if(|c| c != 'x');
            Some(Kind::Atom)
        }
    }

    fn tokens(code: &str) -> usize {
        let mut reader = Reader::<Stuck>::new(code.encode_utf16().collect());
        loop {
            if let Some(tokens) = reader.advance() {
                return tokens.len();
            }
        }
    }

    #[test]
    fn code_has_no_colors_if_its_language_does_not_go_on() {
        assert_eq!(tokens("ab\ncd"), 4);
        assert_eq!(tokens("ab\ncx\nab"), 0);
    }

    #[test]
    fn only_the_start_of_a_very_long_line_has_colors() {
        assert_eq!(tokens(&"a".repeat(20_000)), 10_002);
    }
}
