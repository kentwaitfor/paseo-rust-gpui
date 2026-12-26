//! What a page asks of the window that shows it.

use paseo_browser_link::{FileWish, Held, Key, Message, Point, QuestionId};

use crate::menu::Line;

#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Menu {
        at: Point,
        lines: Vec<Line>,
    },
    /// It shows this and waits for a yes or no.
    Message {
        question: QuestionId,
        message: Message,
    },
    /// It waits for them.
    Files {
        question: QuestionId,
        wish: FileWish,
    },
    /// All of the screen for this page, or not any more.
    Fullscreen(bool),
    Key(UnusedKey),
}

/// A key that the page got first, and has no use for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnusedKey {
    pub key: Key,
    pub repeated: bool,
    pub held: Held,
    /// Whether the keyboard is in a place for text.
    pub writes: bool,
}
