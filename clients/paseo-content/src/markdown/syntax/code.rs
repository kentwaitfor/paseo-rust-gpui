//! The characters of a text as the tokenizers see them.

use super::characters::{PUNCTUATION, SPACES};

/// One character. Line endings and tabs have codes of their own: a tab is `Tab`, followed by a `TabSpace` for each
/// further column that it fills. NUL stays as it is here, but counts as U+FFFD, which it stands for in the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    End,
    Return,
    Feed,
    ReturnFeed,
    Tab,
    TabSpace,
    Char(char),
}

/// What counts next to `*` and `_`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Space,
    Punctuation,
    Other,
}

const TAB_SIZE: usize = 4;

impl Code {
    /// The character if it is one of ASCII, or 0.
    pub fn ascii(self) -> u8 {
        match self {
            Self::Char(c) if c.is_ascii() => c as u8,
            _ => 0,
        }
    }

    pub fn is_end(self) -> bool {
        self == Self::End
    }

    pub fn is_line_ending(self) -> bool {
        matches!(self, Self::Return | Self::Feed | Self::ReturnFeed)
    }

    /// Whether the line has no more characters.
    pub fn ends_line(self) -> bool {
        self.is_end() || self.is_line_ending()
    }

    pub fn is_space(self) -> bool {
        matches!(self, Self::Tab | Self::TabSpace | Self::Char(' '))
    }

    pub fn is_line_ending_or_space(self) -> bool {
        self.is_line_ending() || self.is_space()
    }

    pub fn is_alpha(self) -> bool {
        self.ascii().is_ascii_alphabetic()
    }

    pub fn is_alphanumeric(self) -> bool {
        self.ascii().is_ascii_alphanumeric()
    }

    pub fn is_digit(self) -> bool {
        self.ascii().is_ascii_digit()
    }

    pub fn is_punctuation(self) -> bool {
        self.ascii().is_ascii_punctuation()
    }

    /// Whether it may be in the first part of an email address.
    pub fn is_atext(self) -> bool {
        matches!(self.ascii(), b'#'..=b'\'' | b'*' | b'+' | b'-'..=b'9' | b'=' | b'?' | b'A'..=b'Z' | b'^'..=b'~')
    }

    /// Whether it is a control character of ASCII. Line endings and tabs are, the end is not.
    pub fn is_control(self) -> bool {
        match self {
            Self::End => false,
            Self::Char(c) => c.is_ascii_control() && c != '\0',
            _ => true,
        }
    }

    pub fn group(self) -> Group {
        match self {
            Self::Char('\0') => Group::Punctuation,
            Self::Char(c) if in_ranges(SPACES, c) => Group::Space,
            Self::Char(c) if in_ranges(PUNCTUATION, c) => Group::Punctuation,
            Self::Char(_) => Group::Other,
            _ => Group::Space,
        }
    }

    /// How many bytes it has in the source.
    pub fn size(self) -> usize {
        match self {
            Self::End | Self::TabSpace => 0,
            Self::Return | Self::Feed | Self::Tab => 1,
            Self::ReturnFeed => 2,
            Self::Char(c) => c.len_utf8(),
        }
    }

    /// How much it counts where Paseo's reader has a limit.
    pub fn units(self) -> usize {
        match self {
            Self::Char(c) => c.len_utf16(),
            _ => 1,
        }
    }
}

/// The codes of a whole text, with the end.
pub fn codes(source: &str) -> Vec<Code> {
    let mut codes = Vec::with_capacity(source.len() + 1);
    let mut column = 1usize;
    let mut rest = source.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '\t' => {
                codes.push(Code::Tab);
                let next = column.next_multiple_of(TAB_SIZE);
                codes.extend((column..next).map(|_| Code::TabSpace));
                column = next + 1;
            }
            '\n' => {
                codes.push(Code::Feed);
                column = 1;
            }
            '\r' => {
                codes.push(if rest.next_if_eq(&'\n').is_some() {
                    Code::ReturnFeed
                } else {
                    Code::Return
                });
                column = 1;
            }
            _ => {
                codes.push(Code::Char(c));
                column += c.len_utf16();
            }
        }
    }
    codes.push(Code::End);
    codes
}

/// The text of some codes. A tab stays one unless only a part of it is there.
pub fn text(codes: &[Code]) -> String {
    let mut text = String::with_capacity(codes.len());
    let mut after_tab = false;
    for &code in codes {
        match code {
            Code::End => {}
            Code::Return => text.push('\r'),
            Code::Feed => text.push('\n'),
            Code::ReturnFeed => text.push_str("\r\n"),
            Code::Tab => text.push('\t'),
            Code::TabSpace if after_tab => continue,
            Code::TabSpace => text.push(' '),
            Code::Char('\0') => text.push(char::REPLACEMENT_CHARACTER),
            Code::Char(c) => text.push(c),
        }
        after_tab = code == Code::Tab;
    }
    text
}

/// Whether Paseo's reader takes a character for punctuation. It takes those above U+FFFF for letters.
pub fn is_punctuation(c: char) -> bool {
    in_ranges(PUNCTUATION, c)
}

fn in_ranges(table: &[(u16, u16)], c: char) -> bool {
    u16::try_from(c as u32).is_ok_and(|c| {
        let next = table.partition_point(|&(_, last)| last < c);
        table.get(next).is_some_and(|&(first, _)| first <= c)
    })
}
