//! What this needs from a daemon.

use gpui::{App, Task};
use paseo_composer::profiles::roster::Change;
use paseo_composer::{Available, Setup};

/// Reaches a daemon that keeps agent profiles. An error is what a person reads.
pub trait ProfileStore {
    fn new_id(&self) -> String;

    /// Writes what [`Change::patch`] gives.
    /// Ends with false if there was nothing to change, such as when the profile is gone.
    fn change(&self, change: Change, cx: &App) -> Task<Result<bool, String>>;

    /// The options that an agent with this setup would have.
    fn options(&self, setup: Setup, cx: &App) -> Task<Result<Available, String>>;

    /// Lets the daemon look again how a provider is. What it finds comes with the providers.
    fn look_again(&self, provider: &str, cx: &App) -> Task<Result<(), String>>;
}
