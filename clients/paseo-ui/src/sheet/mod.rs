//! What comes over everything else until the user is done with it.
//!
//! [`panel`] is what comes from below in a narrow window, and how it moves. What needs one says what
//! is in it: a picker, a menu, or a [`form`], which is a dialog in a wide window.

mod cover;
mod form;
mod header;
mod motion;
mod panel;

pub use cover::{Closed, Cover, CoverGone};
pub use form::{Done, Filling};
pub(crate) use form::{Form, init};
pub use header::{Action, subtitle};
pub(crate) use header::{header, search_field, search_row};
pub(crate) use panel::{Gone, Leave, Panel, Stops, panel};
