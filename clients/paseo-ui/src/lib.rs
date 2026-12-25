//! The clients' interface, the same on every target.
//!
//! It draws and reacts, and knows neither the network nor the system it runs on. What is written
//! after Paseo keeps Paseo's names, so that both can be compared.

pub mod color;
pub mod names;
pub mod shell;
mod startup;
pub mod theme;

#[cfg(feature = "driver")]
pub mod driver;
