//! Draws Markdown, code and diffs.

mod blocks;
mod code;
mod diffs;
mod document;
mod face;
pub(crate) mod formula;
mod glyphs;
mod listing;
mod markdown;
mod page;
mod paint;
mod passage;
mod picture;
mod rows;
mod selection;
mod sheet;
mod source;
mod stops;
mod style;

pub use diffs::{Diffs, DiffsEvent, DrawNote, Notes};
pub use listing::Listing;
pub use markdown::{Enlarged, Followed, KnownPlace, Markdown, Press, Reached};
pub use picture::{Bitmap, Picture};
pub use rows::{Rows, Tone};
pub use selection::{Place, Selection, selectable};
pub use source::{Chosen, Covered, Cursor, Form, Source, SourceEvent, VimMode};
pub use style::{Choices, Density};

pub(crate) fn init(keyboard: crate::shortcut::Keyboard, cx: &mut gpui::App) {
    selection::init(keyboard, cx);
    picture::init(cx);
}
