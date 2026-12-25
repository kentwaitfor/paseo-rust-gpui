//! What changed in a file, line by line, as Paseo shows it for a tool call.

mod compare;
mod sequence;
mod unified;

use std::ops::Range;

pub use compare::compare;
pub use unified::parse;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Added,
    Removed,
    /// It is there before and after the change.
    Context,
    /// It tells about the lines around it.
    Header,
}

impl Kind {
    /// What a line of this kind starts with.
    pub fn sign(self) -> &'static str {
        match self {
            Self::Added => "+",
            Self::Removed => "-",
            Self::Context => " ",
            Self::Header => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// With its sign, if it was written with one.
    pub text: String,
    /// The parts that changed, if most of the line did not.
    pub changed: Vec<Range<usize>>,
}

impl Line {
    fn new(kind: Kind, text: String) -> Self {
        Self {
            kind,
            text,
            changed: Vec::new(),
        }
    }

    /// The line of the file, without its sign.
    pub fn code(&self) -> &str {
        self.text
            .strip_prefix(self.kind.sign())
            .unwrap_or(&self.text)
    }
}

fn lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let text = text.replace("\r\n", "\n");
    text.split('\n').map(str::to_owned).collect()
}
