//! Draws what a new tab shows until the user chose what it becomes: an agent, a terminal and more,
//! the terminals of the user's profiles, and the agents that were archived last.
//!
//! Each new tab has a [`NewTabView`]. It hears with [`NewTabView::offer`] what there is, and says
//! with a [`Chosen`] what the user wants.

pub mod names;
mod offer;
mod view;

pub use offer::{ArchivedAgent, Chosen, Offer, Profile};
pub use view::NewTabView;
