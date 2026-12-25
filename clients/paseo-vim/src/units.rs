//! Text as JavaScript counts it, because the columns of the original are counted that way.

/// So far that it is behind the end of every line.
pub const FAR: i64 = 1 << 40;

pub const fn is_far(ch: i64) -> bool {
    ch >= FAR / 2
}

/// One line of the text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line(Vec<u16>);

impl Line {
    pub fn new(text: &str) -> Self {
        Self(text.encode_utf16().collect())
    }

    pub fn len(&self) -> i64 {
        self.0.len() as i64
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn at(&self, ch: i64) -> Option<u16> {
        usize::try_from(ch)
            .ok()
            .and_then(|at| self.0.get(at))
            .copied()
    }

    pub fn is(&self, ch: i64, letter: char) -> bool {
        self.at(ch).and_then(char_of) == Some(letter)
    }

    pub fn is_space_at(&self, ch: i64) -> bool {
        self.at(ch).is_some_and(is_space)
    }

    pub fn slice(&self, from: i64, to: i64) -> String {
        let within = |ch: i64| ch.clamp(0, self.len()) as usize;
        let (from, to) = (within(from), within(to));
        String::from_utf16_lossy(&self.0[from..to.max(from)])
    }

    /// The first letter that is no space, or the end.
    pub fn text_start(&self) -> i64 {
        let start = self.0.iter().position(|unit| !is_space(*unit));
        start.unwrap_or(self.0.len()) as i64
    }
}

pub fn char_of(unit: u16) -> Option<char> {
    char::from_u32(unit.into())
}

pub fn count(text: &str) -> i64 {
    text.encode_utf16().count() as i64
}

/// Where in the text so many units end.
pub fn bytes(text: &str, units: i64) -> usize {
    let mut left = units;
    for (at, letter) in text.char_indices() {
        if left <= 0 {
            return at;
        }
        left -= letter.len_utf16() as i64;
    }
    text.len()
}

/// What `\s` means.
pub fn is_space(unit: u16) -> bool {
    char_of(unit).is_some_and(is_space_char)
}

pub fn is_space_char(letter: char) -> bool {
    letter == '\u{feff}' || letter.is_whitespace() && letter != '\u{85}'
}

pub fn is_blank(text: &str) -> bool {
    text.chars().all(is_space_char)
}

pub fn is_word(unit: u16) -> bool {
    char_of(unit).is_some_and(|letter| letter == '_' || letter.is_alphanumeric())
}

/// What `\w` means, which knows only the letters of ASCII.
pub const fn is_latin(letter: char) -> bool {
    letter == '_' || letter.is_ascii_alphanumeric()
}

/// Whether it is a capital letter, and not only a sign that looks like one.
pub fn is_upper(letter: char) -> bool {
    letter.is_uppercase() && !matches!(letter, '\u{2160}'..='\u{216f}' | '\u{24b6}'..='\u{24cf}')
}

/// The first half of a letter that takes two units, as far as the original looks for it.
pub const fn is_first_half(unit: u16) -> bool {
    matches!(unit, 0xd800..=0xd8ff)
}

pub const fn is_second_half(unit: u16) -> bool {
    matches!(unit, 0xdc00..=0xdfff)
}

/// Reads a text from its start on.
#[derive(Debug, Clone)]
pub struct Scanner<'text> {
    text: &'text str,
    at: usize,
}

impl<'text> Scanner<'text> {
    pub const fn new(text: &'text str) -> Self {
        Self { text, at: 0 }
    }

    pub fn rest(&self) -> &'text str {
        &self.text[self.at..]
    }

    /// How many bytes were read.
    pub const fn at(&self) -> usize {
        self.at
    }

    pub fn is_done(&self) -> bool {
        self.rest().is_empty()
    }

    pub fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    pub fn next(&mut self) -> Option<char> {
        let letter = self.peek()?;
        self.at += letter.len_utf8();
        Some(letter)
    }

    pub fn eat(&mut self, text: &str) -> bool {
        let is_next = self.rest().starts_with(text);
        if is_next {
            self.at += text.len();
        }
        is_next
    }

    pub fn eat_while(&mut self, is_wanted: impl Fn(char) -> bool) -> &'text str {
        let rest = self.rest();
        let end = rest.find(|letter| !is_wanted(letter));
        let eaten = &rest[..end.unwrap_or(rest.len())];
        self.at += eaten.len();
        eaten
    }

    pub fn number(&mut self) -> Option<i64> {
        let digits = self.eat_while(|letter| letter.is_ascii_digit());
        (!digits.is_empty()).then(|| number(digits))
    }
}

/// The number that some digits say, which stops growing before it does harm.
pub fn number(digits: &str) -> i64 {
    let digits = digits.bytes().map(|digit| i64::from(digit - b'0'));
    digits.fold(0, |number, digit| (number * 10 + digit).min(FAR / 4))
}
