//! What a person writes about lines of the changes before an agent gets it.
//!
//! [`Drafts`] keeps the comments of every comparison under its [`Key`]. An [`Editor`] is where one is written.
//! [`attachment`] turns the comments that still have their line into what an agent gets, and [`Sending`] tells
//! whether that can be sent now.

mod attachment;
mod comment;
mod drafts;
mod editor;
mod kept;
mod key;
mod sending;

pub use attachment::{About, attachment};
pub use comment::{Comment, CommentId};
pub use drafts::Drafts;
pub use editor::Editor;
pub use kept::NAME;
pub use key::Key;
pub use sending::{Circumstances, Hindrance, PROMPT, Phase, Sending, sent_of};
