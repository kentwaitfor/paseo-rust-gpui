//! Draws Markdown, code and diffs.

mod blocks;
mod breaks;
mod code;
mod document;
mod face;
mod markdown;
mod page;
mod paint;
mod passage;
mod picture;
mod selection;
mod sheet;
mod style;

pub use markdown::{Enlarged, Followed, KnownPlace, Markdown, Press};
pub use picture::{Bitmap, Picture};
pub use selection::{Place, Selection, selectable};
pub use style::{Choices, Density};

pub(crate) fn init(keyboard: crate::shortcut::Keyboard, cx: &mut gpui::App) {
    selection::init(keyboard, cx);
    picture::init(cx);
}
