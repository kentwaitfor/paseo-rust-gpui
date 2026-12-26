//! The text of a whole file, as Paseo's editor shows it and its reader on phones.
//!
//! All lengths are in points. A page can be so long that they need the precision of `f64`.

pub mod buffer;
pub mod commands;
pub mod comments;
mod document;
pub mod going;
pub mod search;
mod text;
mod wrapping;

pub use document::{Anchor, Document, Hit, Mark, Placed, Setting, Spot, Wrap};
pub use text::Text;
pub use wrapping::Spaces;
