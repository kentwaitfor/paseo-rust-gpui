//! How much of a plan an account has used, and what is left of it.
//!
//! A [`Report`] is about one account at one source. [`list`] keeps those of a host up to date,
//! [`Preferences`] say which of them a person sees and how, and [`card`] and [`summary`] say what
//! stands on a card and in the sidebar.

mod amount;
pub mod card;
pub mod hosts;
pub mod list;
mod pace;
mod preferences;
mod report;
pub mod summary;
pub mod text;

pub use pace::{Pace, pace};
pub use preferences::{DisplayAs, Drop, Pin, Pinned, Preferences};
pub use report::{
    Amount, Balance, Detail, LoginError, Outcome, Problem, Report, ReportId, Snapshot, SourceId,
    Tone, Trouble, Unit, Values, Window,
};
