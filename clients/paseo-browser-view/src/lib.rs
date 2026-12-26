//! Draws the browser tabs, as Paseo has them.
//!
//! ```ignore
//! // Once for the app. `start` starts the program with Chromium, and is `None` where there cannot be one.
//! let tabs = cx.new(|cx| BrowserTabs::new(start, cx));
//! let id = tabs.update(cx, |tabs, cx| tabs.open(id, Some("localhost:3000"), now, cx));
//! // Once for each tab that is drawn. The page goes on without it.
//! let pane = cx.new(|cx| BrowserPane::new(tabs.clone(), id, window, cx));
//! // Its keys count only while it is the tab that the person is in.
//! pane.update(cx, |pane, _| pane.set_active(true));
//! ```

mod bar;
mod clipboard;
#[cfg(target_os = "macos")]
mod layer;
pub mod names;
mod page;
mod pane;
mod picking;
mod picture;
mod tabs;
mod trouble;
mod window;
mod wishes;
mod writing;

pub use pane::BrowserPane;
pub use picking::Picked;
pub use tabs::{BrowserEvent, BrowserTabs, Start, Started};
