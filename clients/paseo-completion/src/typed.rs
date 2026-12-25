//! What somebody is writing at the caret. All places are in bytes.

use std::ops::Range;

/// What JavaScript takes for a space.
pub(crate) const fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || letter.is_whitespace() && letter != '\u{85}'
}

/// The start of a command, such as `/comp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slash {
    /// From the `/` to the caret.
    pub range: Range<usize>,
    pub query: String,
}

/// The start of a file's name, such as `@src/li`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    /// From the `@` to the caret.
    pub range: Range<usize>,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    Command(Slash),
    File(Mention),
}

impl Typed {
    /// What the caret is in or behind, if it is anything.
    pub fn at(text: &str, caret: usize) -> Option<Self> {
        let mention = Mention::at(text, caret).map(Self::File);
        mention.or_else(|| Slash::at(text, caret).map(Self::Command))
    }

    pub fn query(&self) -> &str {
        match self {
            Self::Command(slash) => &slash.query,
            Self::File(mention) => &mention.query,
        }
    }
}

/// From the last of these signs before the caret that can start something.
fn find(
    text: &str,
    caret: usize,
    sign: char,
    can_follow: impl Fn(char) -> bool,
    ends: impl Fn(char) -> bool,
) -> Option<(Range<usize>, String)> {
    let before = &text[..text.floor_char_boundary(caret)];
    let mut signs = before.rmatch_indices(sign);
    let (at, query) = signs.find_map(|(at, sign)| {
        let previous = before[..at].chars().next_back();
        let query = &before[at + sign.len()..];
        let starts = previous.is_none_or(&can_follow) && !query.contains(&ends);
        starts.then_some((at, query))
    })?;
    Some((at..before.len(), query.to_owned()))
}

impl Slash {
    fn at(text: &str, caret: usize) -> Option<Self> {
        let ends = |letter| matches!(letter, '/' | '"' | '\'') || is_space(letter);
        let (range, query) = find(text, caret, '/', is_space, ends)?;
        Some(Self { range, query })
    }

    /// Whether the message begins with it. Only skills are possible elsewhere.
    pub const fn is_at_start(&self) -> bool {
        self.range.start == 0
    }

    /// The text with this command in it, and where the caret goes.
    pub fn complete(&self, text: &str, name: &str) -> (String, usize) {
        let mut own = format!("/{name}");
        if self.range.end == text.len() {
            own.push(' ');
        }
        replace(text, &self.range, &own)
    }
}

impl Mention {
    fn at(text: &str, caret: usize) -> Option<Self> {
        // An `@` after a letter is in an email address.
        let can_follow = |letter: char| !(letter.is_ascii_alphanumeric() || "_+".contains(letter));
        let ends = |letter| matches!(letter, '"' | '\'' | '<' | '>') || is_space(letter);
        let (range, query) = find(text, caret, '@', can_follow, ends)?;
        Some(Self { range, query })
    }

    /// The text with the path of this file in it, and where the caret goes.
    pub fn complete(&self, text: &str, path: &str) -> (String, usize) {
        let path = path.replace('"', "\\\"");
        replace(text, &self.range, &format!("\"{path}\""))
    }
}

fn replace(text: &str, range: &Range<usize>, with: &str) -> (String, usize) {
    let (before, after) = (&text[..range.start], &text[range.end..]);
    (format!("{before}{with}{after}"), range.start + with.len())
}
