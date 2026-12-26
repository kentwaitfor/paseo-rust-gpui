//! The agent profiles of a daemon in the settings: all of them, and the form for one.
//!
//! What a profile is and how the list changes is decided in `paseo_composer::profiles`. This draws
//! it and reaches the daemon through a [`ProfileStore`].

mod drawer;
mod form;
mod look;
pub mod names;
mod page;
mod roster;
mod sheet;
mod store;

pub use form::{ProfileForm, Saved};
pub use page::{ProfilesPage, Reach, remove_question, unable_to_save};
pub use sheet::{ProfileSheet, SheetWish};
pub use store::ProfileStore;
