//! What the daemon and its clients share about Paseo's relay. Nothing here opens a connection, so
//! it also runs in a browser.

mod address;
mod offer;

pub use address::{Address, AddressError};
pub use offer::{Offer, OfferError, Relay, RouteId};

/// Paseo's own relay.
pub const HOSTED: &str = "relay.paseo.sh:443";
