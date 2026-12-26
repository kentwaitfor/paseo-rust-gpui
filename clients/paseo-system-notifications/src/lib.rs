//! The [`System`](paseo_notifications::System) of [`paseo_notifications`] for macOS, for
//! Linux desktops and for browsers.
//!
//! Each reports what happens as an [`Event`], for the [`Board`](paseo_notifications::Board).

use paseo_notifications::NoticeId;

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;

#[cfg(target_family = "wasm")]
pub use browser::Browser;
#[cfg(target_os = "linux")]
pub use linux::{App, Linux};
#[cfg(target_os = "macos")]
pub use mac::Mac;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Whether the person lets the app show notices.
    Answered(bool),
    /// The person wants to see what it is about.
    Clicked(NoticeId),
    /// It's gone, also after a click.
    Closed(NoticeId),
    /// It could not be shown, for this reason. Paseo writes that only into its log.
    Failed(NoticeId, String),
}
