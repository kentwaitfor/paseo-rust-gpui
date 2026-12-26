//! The app starts while it runs already. Then the new one tells the running one what it was started
//! with, and ends. The running one opens another window.
//!
//! Both meet in the app's own folder, so an app with another folder is never asked, and Paseo's
//! neither.

mod launch;
#[cfg(unix)]
mod meeting;

pub use launch::Launch;
#[cfg(unix)]
pub use meeting::{First, Turn, start};

/// Whether every start is to be an app of its own. That is what Paseo's variable
/// `PASEO_DISABLE_SINGLE_INSTANCE_LOCK` says with this value.
pub fn starts_alone(value: Option<&str>) -> bool {
    value == Some("1")
}
