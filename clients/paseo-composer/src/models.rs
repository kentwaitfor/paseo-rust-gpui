//! The list of all models that the user can choose for an agent, by their providers.
//!
//! With several providers there is a rail with them beside the models of one. A search goes through
//! the models of all.

mod list;
mod provider;
mod stack;

pub use list::{
    Active, Entry, Focus, Heading, Item, List, Move, Outcome, Pane, Place, Railed, State,
};
pub use provider::{Fold, Models, Offer, Provider, Row};
pub use stack::{Stack, StackState};
