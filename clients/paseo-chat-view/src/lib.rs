//! Draws a chat with an agent.
//!
//! `paseo-chat` decides what there is to see. This draws it, and says with a [`ChatEvent`] what the
//! user wants. It does not know the connection to the daemon.

mod approval;
mod attached;
mod badge;
mod call_sheet;
mod copy;
mod details;
mod edits;
mod find;
mod footer;
mod fork;
mod known;
mod message;
pub mod names;
mod notes;
mod opened;
mod order;
mod outline;
mod plan;
mod question_form;
mod reveal;
mod rewind;
mod row;
mod scroll;
mod sender;
mod shimmer;
mod stats;
mod tasks;
mod text;
mod texts;
mod view;
mod when;
mod work;

pub use fork::{ForkWish, Forks, Target, TurnEnd};
pub use known::{Colleague, Known, Provider};
pub use rewind::rewinds;
pub use row::Sides;
pub use stats::reported;
pub use view::{ChatEvent, ChatView, Feed, Shows};
