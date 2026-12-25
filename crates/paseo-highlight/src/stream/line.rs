use super::Pattern;

/// A line of code, and how far it is read. It has the operations of CodeMirror's `StringStream`.
///
/// Places are UTF-16 units. A character that needs two of them is read as two halves, as in
/// JavaScript. Each half is a character that has no other use.
pub struct Line<'a> {
    pub text: &'a [u16],
    pub pos: usize,
    /// Where the current token starts.
    pub start: usize,
}

const TAB_SIZE: usize = 4;

pub fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

/// What `\s` in a regular expression matches.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() && c != '\u{85}' || c == '\u{feff}'
}

fn as_char(unit: u16) -> char {
    char::from_u32(unit.into()).unwrap_or_else(|| {
        char::from_u32(0xf_0000 + u32::from(unit)).expect("it is for private use")
    })
}

impl<'a> Line<'a> {
    pub fn new(text: &'a [u16]) -> Self {
        Self {
            text,
            pos: 0,
            start: 0,
        }
    }

    pub fn is_at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    pub fn is_at_start(&self) -> bool {
        self.pos == 0
    }

    pub fn peek(&self) -> Option<char> {
        self.look(0)
    }

    /// The character `offset` from here, which can be before it.
    pub fn look(&self, offset: isize) -> Option<char> {
        let at = self.pos.checked_add_signed(offset)?;
        self.text.get(at).copied().map(as_char)
    }

    pub fn next(&mut self) -> Option<char> {
        let next = self.peek()?;
        self.pos += 1;
        Some(next)
    }

    pub fn eat(&mut self, c: char) -> bool {
        self.eat_if(|next| next == c).is_some()
    }

    pub fn eat_if(&mut self, test: impl Fn(char) -> bool) -> Option<char> {
        let next = self.peek().filter(|next| test(*next))?;
        self.pos += 1;
        Some(next)
    }

    /// Returns whether there was anything to eat.
    pub fn eat_while(&mut self, test: impl Fn(char) -> bool) -> bool {
        let start = self.pos;
        while self.eat_if(&test).is_some() {}
        self.pos > start
    }

    pub fn eat_space(&mut self) -> bool {
        self.eat_while(is_space)
    }

    /// Eats this text, if it comes next.
    pub fn eat_text(&mut self, text: &str) -> bool {
        let is_next = self
            .rest()
            .iter()
            .copied()
            .take(text.encode_utf16().count());
        let is_next = is_next.eq(text.encode_utf16());
        if is_next {
            self.pos += text.encode_utf16().count();
        }
        is_next
    }

    /// Eats what fits the pattern. This can be nothing.
    pub fn eat_pattern(&mut self, pattern: &Pattern) -> bool {
        let found = pattern.find(self.rest());
        self.pos += found.as_ref().map_or(0, |found| found.length());
        found.is_some()
    }

    /// Eats what fits the pattern, and returns its groups.
    pub fn eat_groups<const N: usize>(&mut self, pattern: &Pattern) -> Option<[Option<String>; N]> {
        let rest = self.rest();
        let found = pattern.find(rest)?;
        self.pos += found.length();
        Some(std::array::from_fn(|index| {
            found.group(rest, index + 1).map(String::from_utf16_lossy)
        }))
    }

    pub fn sees(&self, pattern: &Pattern) -> bool {
        pattern.find(self.rest()).is_some()
    }

    pub fn rest(&self) -> &'a [u16] {
        &self.text[self.pos.min(self.text.len())..]
    }

    pub fn skip_to_end(&mut self) {
        self.pos = self.text.len();
    }

    /// Goes past the next `*/`. Without one it goes to the end of the line and returns false.
    pub fn skip_past_comment(&mut self) -> bool {
        let mut is_star = false;
        while let Some(c) = self.next() {
            if is_star && c == '/' {
                return true;
            }
            is_star = c == '*';
        }
        false
    }

    /// The last character before this place that is not a space.
    pub fn last_before(&self, end: usize) -> Option<char> {
        let mut before = self.text[..end].iter().rev().map(|unit| as_char(*unit));
        before.find(|c| !is_space(*c))
    }

    /// Goes right before the next `c`, if there is one.
    pub fn skip_to(&mut self, c: char) -> bool {
        let found = self.rest().iter().position(|unit| as_char(*unit) == c);
        self.pos += found.unwrap_or(0);
        found.is_some()
    }

    pub fn back_up(&mut self, count: usize) {
        self.pos -= count;
    }

    /// The token as far as it is read.
    pub fn current(&self) -> String {
        String::from_utf16_lossy(&self.text[self.start..self.pos])
    }

    /// Whether the whole line is this text.
    pub fn is(&self, text: &str) -> bool {
        self.text.iter().copied().eq(text.encode_utf16())
    }

    fn width(&self, end: usize) -> usize {
        self.text[..end].iter().fold(0, |width, unit| {
            width
                + if as_char(*unit) == '\t' {
                    TAB_SIZE - width % TAB_SIZE
                } else {
                    1
                }
        })
    }

    /// How far the token is from the start of the line.
    pub fn column(&self) -> usize {
        self.width(self.start)
    }

    pub fn indentation(&self) -> usize {
        let spaces = self
            .text
            .iter()
            .take_while(|unit| is_space(as_char(**unit)));
        self.width(spaces.count())
    }
}
