//! Draws Markdown, code and diffs.

mod blocks;
mod breaks;
mod code;
mod face;
mod markdown;
mod page;
mod paint;
mod passage;
mod selection;
mod sheet;
mod style;

pub use markdown::{Followed, KnownPlace, Markdown, Press};
pub(crate) use selection::init;
pub use selection::{Place, Selection, selectable};
pub use style::{Choices, Density};
