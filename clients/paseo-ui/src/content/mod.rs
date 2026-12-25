//! Draws Markdown, code and diffs.

mod blocks;
mod breaks;
mod code;
mod diffs;
mod document;
mod face;
mod listing;
mod markdown;
mod page;
mod paint;
mod passage;
mod picture;
mod plain;
mod rows;
mod selection;
mod sheet;
mod style;

pub use diffs::{Diffs, DiffsEvent};
pub use listing::Listing;
pub use markdown::{Enlarged, Followed, KnownPlace, Markdown, Press};
pub use picture::{Bitmap, Picture, thumbnail};
pub use rows::{Rows, Tone, Wrapped};
pub use selection::{Match, Place, Selection, selectable};
pub use plain::{Lettering, Plain};
pub use style::{Choices, Density};

pub(crate) fn init(keyboard: crate::shortcut::Keyboard, cx: &mut gpui::App) {
    selection::init(keyboard, cx);
    picture::init(cx);
}
