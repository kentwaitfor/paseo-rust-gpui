//! What the app tells a person through their system while they look elsewhere.
//!
//! The daemon picks the client that tells it: the one its user used last, and none while they look at
//! the agent or the terminal. So several windows, devices or hosts do not tell the same twice. The
//! rest is here:
//!
//! 1. A [`Teller`] for each daemon makes a [`Notice`] of a message, if the person wants to know it and
//!    does not see it already.
//! 2. The [`Board`] shows the notices of all daemons through the [`System`], and says what a click opens.
//! 3. [`waiting`] counts what stands on the app's icon, and [`TabSign`] is the icon of the browser's tab.
//!
//! Phones get their notices from the daemon as push messages, and show none of these.

mod board;
mod destination;
mod notice;
mod signs;
pub mod testing;
mod text;

pub use board::{Board, NoticeId, Permission, Place, Sent, Shown, System};
pub use destination::{Destination, PluginDestination, PluginOpens};
pub use notice::{Notice, Sight, Teller};
pub use signs::{Listed, TabSign, waiting};
