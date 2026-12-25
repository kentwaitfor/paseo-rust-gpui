//! Draws a chat with an agent.
//!
//! `paseo-chat` decides what there is to see. This draws it, and says with a [`ChatEvent`] what the
//! user wants. It does not know the connection to the daemon.

mod copy;
mod edits;
mod footer;
mod message;
pub mod names;
mod row;
mod scrollbar;
mod text;
mod view;
mod when;

pub use view::{ChatEvent, ChatView, Feed};
