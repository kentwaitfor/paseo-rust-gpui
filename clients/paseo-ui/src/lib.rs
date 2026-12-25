//! The clients' interface, the same on every target.
//!
//! It draws and reacts, and knows neither the network nor the system it runs on. What is written
//! after Paseo keeps Paseo's names, so that both can be compared.

mod button;
pub mod color;
mod control;
mod floating;
mod font;
mod icon;
pub mod layout;
pub mod names;
pub mod pointer;
pub mod shell;
pub mod shortcut;
mod sidebar;
mod slide;
mod startup;
mod swipe;
pub mod theme;

#[cfg(feature = "driver")]
pub mod driver;
