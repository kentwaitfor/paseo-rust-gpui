//! The browser tabs of the clients, as Paseo has them.
//!
//! The pages themselves are in a program with Chromium. This decides what it is asked, and what its answers mean for a
//! tab. It starts nothing and draws nothing: [`Engine`] is the program, and whoever draws a tab gives its answers here.

mod address;
mod browser;
mod browsers;
mod engine;
mod icons;
mod keys;
mod pages;
mod viewport;

pub use address::{Address, Refused};
pub use browser::{Browser, BrowserId, Routing};
pub use browsers::Browsers;
pub use engine::{Engine, Picture, Pictures, Told};
pub use icons::Icons;
pub use keys::PageKey;
pub use pages::{Drawing, Heard, Pages, Running, Trouble};
pub use viewport::{DEVICES, Device, DeviceKind, Viewport};
