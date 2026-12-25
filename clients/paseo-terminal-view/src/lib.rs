//! Draws the terminals of the clients with GPUI.
//!
//! What to draw and where is decided in `paseo-terminal`, which does not know GPUI. This crate does
//! not know the rest of the interface, nor which engine reads the output of a terminal.

pub mod font;
mod input;
pub mod picture;
pub mod view;
