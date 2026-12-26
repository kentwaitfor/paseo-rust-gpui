//! Draws the button that opens a workspace, or the file in front, in another program.
//!
//! [`OpenButton`] is given which programs there are, and says with an [`OpenEvent`] what somebody
//! wants. It starts nothing and keeps nothing by itself.

mod button;
mod drawing;
pub mod names;
mod targets;

pub use button::{OpenButton, OpenEvent};
pub use targets::{Opens, Shown};

/// What a toast says if a program can't be started and nobody knows why.
pub const FAILED: &str = "Failed to open workspace";
