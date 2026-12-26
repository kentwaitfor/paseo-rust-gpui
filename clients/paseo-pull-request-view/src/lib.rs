//! Draws the pull request of a workspace: its state, its checks and what people wrote about it.
//!
//! [`Panel`] shows what it is told and asks for nothing itself.

mod activity;
mod checks;
mod head;
pub mod names;
mod panel;
mod parts;
mod pipeline;
mod split;
mod texts;
mod waiting;

pub use panel::{Jobs, Panel, PanelEvent, Shown, Told};
