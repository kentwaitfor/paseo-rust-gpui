//! Where a user finds help: the menu in the sidebar and the report about the app.
//!
//! ```ignore
//! let help = cx.new(|cx| HelpButton::in_footer(cx));
//! let rest = cx.new(|cx| HelpButton::in_full_footer(cx));
//! let more = cx.new(|cx| HelpButton::on_phone(cx));
//! let rest = Some(HelpButton::rest_of_footer(&rest));
//! shell.show_menus(Menus { help: Some(help.into()), rest, more: Some(more.into()) }, cx);
//! // When it is asked for:
//! let report = cx.new(|cx| Diagnostics::new(collect, cx));
//! shell.open_sheet(names::DIAGNOSTICS, report, window, cx);
//! ```

mod diagnostics;
mod help;
pub mod names;

pub use diagnostics::{Collect, Diagnostics, Stage};
pub use help::{HelpButton, HostVersion, Version, Wish};
