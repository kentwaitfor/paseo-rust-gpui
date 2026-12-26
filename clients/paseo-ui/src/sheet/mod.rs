//! What comes over everything else until the user is done with it.
//!
//! [`panel`] is what comes from below in a narrow window, and how it moves. What needs one says what
//! is in it: a picker, a menu, or a [`form`], which is a dialog in a wide window. A [`TabSheet`] holds
//! what a wide window shows in a tab.

mod cover;
mod form;
mod header;
mod motion;
mod panel;
mod tab;

pub use cover::{Closed, Cover, CoverGone};
pub(crate) use form::{CloseSheet, Form, init};
pub use form::{Done, Filling};
pub use header::{Action, subtitle};
pub(crate) use header::{header, search_field, search_row};
pub(crate) use panel::{Gone, Leave, Panel, Stops, panel};
pub(crate) use tab::TALL;
pub use tab::{TabHeader, TabSheet, TabSheetEvent};
