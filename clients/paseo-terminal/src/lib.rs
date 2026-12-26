//! What a terminal of the clients does, without drawing it: how it follows the daemon, what keys
//! and the mouse send, and who decides its size.
//!
//! The rules are those of Paseo's app on a computer, which draws its terminals with xterm.js. No
//! time passes here by itself, as in `paseo-client`.

pub mod attachment;
pub mod blinking;
pub mod claims;
pub mod colors;
pub mod drawing;
pub mod drawn;
pub mod engine;
pub mod keyboard;
pub mod links;
pub mod modes;
pub mod mouse;
pub mod moving;
pub mod paste;
pub mod paths;
pub mod profiles;
pub mod screen;
pub mod scrolling;
pub mod search;
pub mod selection;
pub mod session;
pub mod shared;
pub mod size;
pub mod stream;
pub mod terminal;
pub mod touching;
