use std::rc::Rc;

use crate::languages::{self, Reading};
use crate::parsed::Parsed;
use crate::{Language, Styles};

/// Paseo leaves the code of larger files without colors in diffs.
pub const MAX_SOURCE_BYTES: usize = 768 * 1024;
/// How much one step does.
const READS_PER_STEP: usize = 200;
const LINES_PER_STEP: usize = 200;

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
    lines: Vec<&'code str>,
    language: Option<Language>,
    first_lines: usize,
    state: State<'code>,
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

enum State<'code> {
    Start,
    Reading {
        reading: Box<dyn Reading>,
        code: Rc<[u16]>,
        wanted: Wanted,
    },
    Painting {
        parsed: Parsed,
        writer: Writer<'code>,
        code: Rc<[u16]>,
        wanted: Wanted,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    FirstLines,
    All,
}

impl<'code> Highlighting<'code> {
    pub fn new(code: &'code str, language: Option<Language>) -> Self {
        Self {
            lines: code.split('\n').collect(),
            language,
            first_lines: 0,
            state: State::Start,
        }
    }

    /// Colors this many lines before the others. If the code has fewer than twice as many, that would only take
    /// longer, so it is left out.
    pub fn first_lines(mut self, count: usize) -> Self {
        self.first_lines = count;
        self
    }

    /// Does the next short piece of work. After [`Step::Done`] it starts again.
    pub fn step(&mut self) -> Step<'code> {
        match std::mem::replace(&mut self.state, State::Start) {
            State::Start => {
                let code: Rc<[u16]> = self.lines.join("\n").encode_utf16().collect();
                let has_first =
                    self.first_lines > 0 && self.first_lines < self.lines.len().div_ceil(2);
                let wanted = if has_first {
                    Wanted::FirstLines
                } else {
                    Wanted::All
                };
                self.read(code, wanted)
            }
            State::Reading {
                mut reading,
                code,
                wanted,
            } => {
                match (0..READS_PER_STEP).find_map(|_| reading.advance()) {
                    Some(parsed) => {
                        let writer = Writer::new(self.count(wanted));
                        self.state = State::Painting {
                            parsed,
                            writer,
                            code,
                            wanted,
                        };
                    }
                    None => {
                        self.state = State::Reading {
                            reading,
                            code,
                            wanted,
                        }
                    }
                }
                Step::Working
            }
            State::Painting {
                parsed,
                mut writer,
                code,
                wanted,
            } => {
                writer.paint(&parsed, &self.lines, code.len(), self.count(wanted));
                if writer.next_line < self.count(wanted) {
                    self.state = State::Painting {
                        parsed,
                        writer,
                        code,
                        wanted,
                    };
                    return Step::Working;
                }
                let mut lines = writer.finish();
                if wanted == Wanted::All {
                    return Step::Done(lines);
                }
                lines.extend(
                    self.lines[self.first_lines..]
                        .iter()
                        .map(|line| plain(line)),
                );
                self.read(code, Wanted::All);
                Step::FirstLines(lines)
            }
        }
    }

    fn read(&mut self, code: Rc<[u16]>, wanted: Wanted) -> Step<'code> {
        let started = self
            .language
            .and_then(|language| languages::start(language, code.clone()));
        let Some(mut reading) = started else {
            return Step::Done(self.lines.iter().map(|line| plain(line)).collect());
        };
        if wanted == Wanted::FirstLines {
            let first = &self.lines[..self.first_lines];
            reading.stop_at(
                first
                    .iter()
                    .map(|line| line.encode_utf16().count() + 1)
                    .sum(),
            );
        }
        self.state = State::Reading {
            reading,
            code,
            wanted,
        };
        Step::Working
    }

    fn count(&self, wanted: Wanted) -> usize {
        match wanted {
            Wanted::FirstLines => self.first_lines,
            Wanted::All => self.lines.len(),
        }
    }
}

fn plain(line: &str) -> Line<'_> {
    vec![Token {
        text: line,
        styles: None,
    }]
}

/// Cuts styled stretches of the code into the tokens of each line. It gets them in order.
struct Writer<'code> {
    done: Vec<Line<'code>>,
    next_line: usize,
    /// Where the next lines start.
    from: usize,
    line: usize,
    /// How far the current line is written, in bytes, and the same place in the whole code.
    written: usize,
    at: usize,
}

impl<'code> Writer<'code> {
    fn new(count: usize) -> Self {
        Self {
            done: vec![Vec::new(); count],
            next_line: 0,
            from: 0,
            line: 0,
            written: 0,
            at: 0,
        }
    }

    /// Paints some more lines.
    fn paint(&mut self, parsed: &Parsed, lines: &[&'code str], end: usize, count: usize) {
        let last = count.min(self.next_line + LINES_PER_STEP);
        let length: usize = lines[self.next_line..last]
            .iter()
            .map(|line| line.encode_utf16().count() + 1)
            .sum();
        let to = end.min(self.from + length);
        parsed.paint(self.from..to, &mut |range, styles| {
            self.write(lines, range.start, None);
            self.write(lines, range.end, Some(styles));
        });
        self.write(lines, to, None);
        self.next_line = last;
        self.from = to;
    }

    /// Writes everything up to a place in the code.
    fn write(&mut self, lines: &[&'code str], to: usize, styles: Option<&Styles>) {
        while self.at < to {
            let rest = &lines[self.line][self.written..];
            let mut bytes = 0;
            for c in rest.chars() {
                if self.at >= to {
                    break;
                }
                self.at += c.len_utf16();
                bytes += c.len_utf8();
            }
            if bytes > 0 {
                let line = lines[self.line];
                let text = self.written..self.written + bytes;
                match self.done[self.line].last_mut() {
                    Some(last) if last.styles.as_ref() == styles => {
                        last.text = &line[self.written - last.text.len()..text.end];
                    }
                    _ => self.done[self.line].push(Token {
                        text: &line[text],
                        styles: styles.cloned(),
                    }),
                }
                self.written += bytes;
            }
            if self.at < to {
                // The end of the line.
                self.at += 1;
                self.line += 1;
                self.written = 0;
            }
        }
    }

    fn finish(mut self) -> Vec<Line<'code>> {
        for line in self.done.iter_mut().filter(|line| line.is_empty()) {
            line.push(Token {
                text: "",
                styles: None,
            });
        }
        self.done
    }
}
