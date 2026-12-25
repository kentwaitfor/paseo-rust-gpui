//! A terminal as Paseo keeps it, on top of an engine.

use crate::engine::{Engine, Question, Signal};
use crate::input_modes::{InputModes, ModeTracker};
use crate::palette::{ColorScheme, Palette};
use crate::save::{self, Saved};
use crate::size::Size;

/// Something that the owner of the terminal has to act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// An answer for the program. Only the daemon may send it, because every client shows the same
    /// output and would answer once more.
    Reply(String),
    Title(String),
    /// The shell says that a command ended, with its exit code if it knows that.
    CommandFinished(Option<i64>),
}

#[derive(Debug)]
pub struct Screen<E> {
    engine: E,
    palette: Palette,
    input: ModeTracker,
    /// The program wants to hear when the color scheme changes.
    scheme_news: bool,
}

impl<E: Engine> Screen<E> {
    /// `history` is the most lines to keep above the screen.
    pub fn new(size: Size, history: usize, palette: Palette) -> Self {
        Self {
            engine: E::new(size, history),
            palette,
            input: ModeTracker::default(),
            scheme_news: false,
        }
    }

    /// The cells, the cursor and the modes.
    pub fn engine(&self) -> &E {
        &self.engine
    }

    pub fn input_modes(&self) -> InputModes {
        self.input.modes()
    }

    /// Takes the next part of the program's output, which can end anywhere.
    pub fn write(&mut self, output: &[u8]) -> Vec<Event> {
        let signals = self.engine.write(output);
        let mut events: Vec<Event> = signals
            .into_iter()
            .filter_map(|signal| self.act_on(signal))
            .collect();
        // Paseo answers these after everything else in the same output.
        events.extend(self.input.feed(output).into_iter().map(Event::Reply));
        events
    }

    pub fn resize(&mut self, size: Size) {
        self.engine.resize(size);
    }

    /// Returns what to tell a program that wants to hear about the color scheme.
    pub fn set_palette(&mut self, palette: Palette) -> Option<String> {
        let before = std::mem::replace(&mut self.palette, palette).scheme();
        let changed = before != palette.scheme();
        (changed && self.scheme_news).then(|| scheme_report(palette.scheme()))
    }

    /// Everything a client needs to show the same terminal, with at most this much of the history.
    pub fn save(&mut self, history: Option<usize>) -> Saved {
        save::save(&mut self.engine, self.input.modes(), history)
    }

    fn act_on(&mut self, signal: Signal) -> Option<Event> {
        match signal {
            Signal::Title(title) => Some(Event::Title(title)),
            Signal::Question(question) => Some(Event::Reply(self.answer(question))),
            Signal::SchemeNews(on) => {
                self.scheme_news = on;
                None
            }
            Signal::Shell(message) => command_finished(&message),
        }
    }

    fn answer(&self, question: Question) -> String {
        match question {
            Question::Attributes => "\x1b[?62;4;22c".into(),
            Question::Status => "\x1b[0n".into(),
            Question::Cursor {
                row,
                column,
                private,
            } => {
                let mark = if private { "?" } else { "" };
                format!("\x1b[{mark}{row};{column}R")
            }
            Question::Scheme => scheme_report(self.palette.scheme()),
            Question::SchemeNews => {
                let state = if self.scheme_news { 1 } else { 2 };
                format!("\x1b[?2031;{state}$y")
            }
            Question::Foreground => color_report(10, self.palette.foreground()),
            Question::Background => color_report(11, self.palette.background()),
            Question::CursorColor => color_report(12, self.palette.cursor()),
        }
    }
}

fn scheme_report(scheme: ColorScheme) -> String {
    match scheme {
        ColorScheme::Dark => "\x1b[?997;1n".into(),
        ColorScheme::Light => "\x1b[?997;2n".into(),
    }
}

fn color_report(code: u8, color: crate::Rgb) -> String {
    let crate::Rgb { red, green, blue } = color;
    format!("\x1b]{code};rgb:{red:02x}{red:02x}/{green:02x}{green:02x}/{blue:02x}{blue:02x}\x1b\\")
}

/// `D` or `D;<exit code>`. The other messages of the shell integration mean nothing here.
fn command_finished(message: &str) -> Option<Event> {
    let rest = message.strip_prefix('D')?;
    if rest.is_empty() {
        return Some(Event::CommandFinished(None));
    }
    let code = rest.strip_prefix(';')?;
    let digits = code.strip_prefix('-').unwrap_or(code);
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(Event::CommandFinished(Some(code.parse().ok()?)))
}
