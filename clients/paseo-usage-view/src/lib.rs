//! Draws how much of their plans the accounts of a host have used.
//!
//! [`Usage`] knows the reports of all hosts and asks for them through [`Hosts`]. The
//! [`UsageDialog`], the [`UsagePage`] of the settings and the [`UsageRow`] of the sidebar show them.

mod card;
mod dialog;
mod drawing;
mod known;
pub mod names;
mod options;
mod page;
mod row;
mod surface;

pub use dialog::UsageDialog;
pub use known::{Hosts, KnownHost, Setting, Told, Usage, UsageEvent};
pub use page::UsagePage;
pub use row::{Lines, UsageRow, UsageRowEvent};
