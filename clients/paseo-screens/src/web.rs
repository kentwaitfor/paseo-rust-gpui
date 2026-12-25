//! What the screens need of the web.

use crate::Fetched;

pub trait Web {
    /// Loads a picture from an address with `http:` or `https:`. As in Paseo this happens as soon as
    /// a text shows it, without a question to the user.
    fn load(&self, address: &str) -> Fetched;
}
