//! The keyboard shortcuts of the app: which there are, which one a key runs, and what a person changed about them.
//!
//! It knows neither where keys come from nor how an action is done.

mod action;
mod changes;
mod key;
mod recorder;
mod sections;
mod shortcuts;
mod table;
mod when;

pub use action::Action;
pub use changes::{CHANGES, Changes};
pub use key::{Digit, Keys, Meeting, Modifier, Press, Unreadable, shown_key, written};
pub use recorder::{Recorder, Verdict};
pub use sections::{Row, Section};
pub use shortcuts::{Actions, Conflict, Found, Outcome, Run, Shortcut, Shortcuts};
pub use table::Id;
pub use when::{Focus, Platform, Situation};
