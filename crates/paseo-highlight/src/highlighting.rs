use crate::{Language, Styles};

/// Paseo leaves the code of larger files without colors in diffs.
pub const MAX_SOURCE_BYTES: usize = 768 * 1024;

/// A piece of a line. Pieces without a style have none, and keep the color of plain text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token<'code> {
    pub text: &'code str,
    pub styles: Option<Styles>,
}

/// The tokens of one line, without its `\n`. Together they are the whole line, and an empty line has one empty
/// token.
pub type Line<'code> = Vec<Token<'code>>;

/// Colors all of `code`, which takes a moment for a large file. `file` is a name, a path or, for a code block
/// in markdown, just the language, such as `ts`.
pub fn highlight<'code>(code: &'code str, file: &str) -> Vec<Line<'code>> {
    let mut work = Highlighting::new(code, Language::of_file(file));
    loop {
        if let Step::Done(lines) = work.step() {
            return lines;
        }
    }
}

/// Colors `code` like [`highlight`], but gives up if it is over [`MAX_SOURCE_BYTES`] or as soon as
/// `is_cancelled` says so, which it is asked between short steps.
pub fn highlight_unless<'code>(
    code: &'code str,
    file: &str,
    mut is_cancelled: impl FnMut() -> bool,
) -> Option<Vec<Line<'code>>> {
    if code.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let mut work = Highlighting::new(code, Language::of_file(file));
    while !is_cancelled() {
        if let Step::Done(lines) = work.step() {
            return Some(lines);
        }
    }
    None
}

/// Colors code in short steps, so that a thread with other work to do can take breaks.
pub struct Highlighting<'code> {
    code: &'code str,
    /// Used once the first language is added.
    _language: Option<Language>,
}

/// What one step of [`Highlighting`] brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step<'code> {
    /// Nothing to show yet.
    Working,
    /// All lines, but only the first ones have styles. It comes at most once, before [`Step::Done`].
    FirstLines(Vec<Line<'code>>),
    Done(Vec<Line<'code>>),
}

impl<'code> Highlighting<'code> {
    pub fn new(code: &'code str, language: Option<Language>) -> Self {
        Self {
            code,
            _language: language,
        }
    }

    /// Does the next short piece of work. After [`Step::Done`] it starts again.
    pub fn step(&mut self) -> Step<'code> {
        Step::Done(
            self.code
                .split('\n')
                .map(|text| vec![Token { text, styles: None }])
                .collect(),
        )
    }
}
