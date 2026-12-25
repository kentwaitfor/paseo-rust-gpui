//! Draws the setup that a new user goes through, as Paseo's app does: a dialog with a list of steps
//! beside the open one, and in a narrow window a sheet with the step alone.
//!
//! [`FirstSetup`] fills a sheet of the [`paseo_ui::shell::Shell`]. It asks with [`SetupEvent`] for
//! what it can't do itself.

pub mod names;
mod rail;
mod setup;
mod steps;

pub use setup::{FirstSetup, SetupEvent};
