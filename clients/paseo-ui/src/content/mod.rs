//! Draws Markdown, code and diffs.

mod blocks;
mod code;
mod diagram;
mod diffs;
mod document;
mod face;
mod glyphs;
mod listing;
mod markdown;
mod page;
mod paint;
mod passage;
pub(crate) mod picture;
mod plain;
mod rows;
mod selection;
mod sheet;
mod source;
mod style;

pub use diffs::{Diffs, DiffsEvent};
pub use listing::Listing;
pub use markdown::{Enlarged, Followed, Hovered, KnownPlace, Markdown, Press, Reshaped};
pub use picture::{Bitmap, Picture, thumbnail};
pub use plain::{Lettering, Plain};
pub use rows::{Rows, Tone, Wrapped};
pub use selection::{Match, Place, Selection, selectable};
pub use source::{Cursor, Form, Source};
pub use style::{Choices, Density};

pub(crate) fn init(keyboard: crate::shortcut::Keyboard, cx: &mut gpui::App) {
    selection::init(keyboard, cx);
    picture::init(cx);
}
