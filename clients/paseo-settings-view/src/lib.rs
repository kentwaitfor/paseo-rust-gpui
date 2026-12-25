//! Draws the settings, as Paseo's app does: a list of pages, and beside it the open one. In a narrow
//! window it is one or the other.
//!
//! [`Choices`] holds what a person chose and keeps it. [`SettingsScreen`] fills the window of a
//! [`paseo_ui::shell::Shell`].

mod appearance;
mod chat;
mod choices;
mod confirm;
mod host;
mod host_look;
mod hosts;
mod list;
pub mod names;
mod notifications;
mod page;
mod parts;
mod preview;
mod screen;
mod select;
mod theme_tile;
mod typed;

pub use choices::Choices;
pub use host::{Host, Reach};
pub use hosts::{Known, Problem, Speed, Way};
pub use page::{AppPage, HostPage, Page};
pub use screen::{HostChange, Leave, SettingsScreen};
